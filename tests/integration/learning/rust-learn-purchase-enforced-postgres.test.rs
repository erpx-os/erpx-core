#![allow(dead_code)]
#[path = "../../support/finance/review-composition.rs"]
mod review;
use erpx_learning_server::public::learning_http::{LearningHttpTarget, learning_http_router};
use erpx_platform_composition::finance_journal_detail_http::FinanceJournalReadScopeHeaders;
use erpx_platform_composition::learning::{LearningBackend, LearningConfiguration, LearningService};
use erpx_platform_shared_server::public::{Clock, CompanyId, HoldingId};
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
    let service = LearningService::new(
        p.authorizer.clone(),
        LearningConfiguration::new(
            HoldingId::new("h001").unwrap(),
            CompanyId::new("company").unwrap(),
            true,
        ),
        p.system.scenario.clock.clone(),
    );
    let backend = LearningBackend::new(
        Arc::new(review::account::fixture::account::policy()),
        Arc::new(FinanceJournalReadScopeHeaders),
        Arc::new(service),
    );
    learning_http_router(vec![LearningHttpTarget {
        host: "acme.example.test".into(),
        holding_slug: "acme".into(),
        origin: "https://acme.example.test".into(),
        backend: Arc::new(backend),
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
        "UPDATE assignments SET modules_json='[\"learning\"]',version=$1 WHERE id='finance-fixture-a'",
    )
    .bind(version)
    .execute(pool)
    .await
    .unwrap();
    sqlx::raw_sql(
        "UPDATE assignments SET modules_json='[\"learning\"]' WHERE id='finance-fixture-b'",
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

async fn seed_org(p: &review::Prepared) {
    let pool = p.system.holdings[0].raw();
    sqlx::raw_sql(
        "UPDATE assignments SET valid_from=0,valid_until=9000000000000 WHERE id IN ('finance-fixture-a','finance-fixture-b');\
         INSERT INTO organization_nodes(id,kind,slug,display_name,parent_id,company_id,branch_id,status) \
         VALUES('branch','branch','branch','Branch','company','company','branch','active'),\
         ('department','department','department','Department','branch','company','branch','active') ON CONFLICT DO NOTHING;\
         INSERT INTO hr_people(id,user_id,company_id,legal_name,country_code,status,created_by,created_at,updated_at) \
         VALUES('person-learner','fixture-a','company','Learner','TH','active','fixture',0,0) ON CONFLICT DO NOTHING;\
         INSERT INTO hr_engagements(id,person_id,company_id,branch_id,department_id,worker_type,employment_type,status,start_date,job_title,currency,created_by,created_at,updated_at) \
         VALUES('engagement-learner','person-learner','company','branch','department','employee','salaried','active','2020-01-01','Learner','THB','fixture',0,0) ON CONFLICT DO NOTHING",
    )
    .execute(pool)
    .await
    .unwrap();
}

async fn insert_grant(p: &review::Prepared) {
    let pool = p.system.holdings[0].raw();
    let now = p.system.scenario.clock.now().get();
    let mut tx = pool.begin().await.unwrap();
    sqlx::query(
        "INSERT INTO company_package_grants(company_id,package_id,package_version,state,starts_at,ends_at,version,reason,evidence,updated_at) \
         VALUES('company','learn',1,'active',0,$1,1,'Synthetic Learning purchase','Public synthetic evidence',$2) ON CONFLICT DO NOTHING",
    )
    .bind(now + 3_600_000)
    .bind(now)
    .execute(&mut *tx)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO company_package_grant_events(id,company_id,package_id,actor_id,request_hash,before_json,after_json,created_at) \
         SELECT 'learn-enforced-purchase',company_id,package_id,'fixture-a','synthetic-request',NULL, \
         jsonb_build_object('companyId',company_id,'packageId',package_id,'packageVersion',package_version,'state',state,'startsAt',starts_at,'endsAt',ends_at,'version',version,'reason',reason,'evidence',evidence),$1 \
         FROM company_package_grants WHERE company_id='company' AND package_id='learn'",
    )
    .bind(now)
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
}

async fn course_count(p: &review::Prepared) -> i64 {
    let pool = p.system.holdings[0].raw();
    sqlx::query_scalar("SELECT count(*)::bigint FROM learning_courses WHERE company_id='company'")
        .fetch_one(pool)
        .await
        .unwrap()
}

#[tokio::test]
async fn enforced_refuses_course_create_without_grant_then_allows_with_active_grant() {
    let mode = std::env::var("ERPX_LEARNING_PACKAGE_ENFORCEMENT").unwrap();
    let environment = std::env::var("ERPX_ENVIRONMENT").unwrap();
    assert_eq!(mode, "enforced");
    assert_eq!(environment, "local");
    eprintln!(
        "fleet713 enforced env applied ERPX_LEARNING_PACKAGE_ENFORCEMENT={mode} ERPX_ENVIRONMENT={environment}"
    );
    review::account::with_system(|system| async move {
        let p = review::setup_with_finance(system, false).await;
        grant(
            &p,
            2,
            &[
                "records.read",
                "records.write",
                "records.review",
                "module.learning.read",
            ],
            4,
        )
        .await;
        seed_org(&p).await;
        let addr = serve(router(&p)).await;
        let maker = p.maker_token.expose();
        assert_eq!(course_count(&p).await, 0);
        let deny_body = serde_json::json!({
            "title": "Enforced denied course",
            "description": "Created without a learn package grant must fail closed.",
            "provider": "Internal academy",
            "durationMinutes": 30,
            "requiredFor": "equipment_operator"
        })
        .to_string();
        let mut dh = hdrs(&maker, "finance-fixture-a", "4", Some("learn-enforced-deny-1"));
        dh.push(("content-type".to_owned(), "application/json".to_owned()));
        let (status, denied) = call(
            addr,
            "POST",
            "/api/v1/holdings/acme/learning/courses",
            dh,
            Some(deny_body),
        )
        .await;
        assert_eq!(status, 403, "{denied}");
        assert_eq!(
            denied["error"]["code"], "LEARNING_PURCHASE_REQUIRED",
            "{denied}"
        );
        assert_eq!(course_count(&p).await, 0);
        insert_grant(&p).await;
        let allow_body = serde_json::json!({
            "title": "Enforced allowed course",
            "description": "Created with an active learn package grant succeeds.",
            "provider": "Internal academy",
            "durationMinutes": 30,
            "requiredFor": "equipment_operator"
        })
        .to_string();
        let mut ah = hdrs(&maker, "finance-fixture-a", "4", Some("learn-enforced-allow-1"));
        ah.push(("content-type".to_owned(), "application/json".to_owned()));
        let (status, allowed) = call(
            addr,
            "POST",
            "/api/v1/holdings/acme/learning/courses",
            ah,
            Some(allow_body),
        )
        .await;
        assert_eq!(status, 200, "{allowed}");
        assert_eq!(allowed["data"]["status"], "draft", "{allowed}");
        assert_eq!(allowed["data"]["version"], 1, "{allowed}");
        assert_eq!(course_count(&p).await, 1);
    })
    .await;
}

fn chdrs(token: &str, assignment: &str, version: &str, key: &str) -> Vec<(String, String)> {
    let mut headers = hdrs(token, assignment, version, Some(key));
    headers.push(("content-type".to_owned(), "application/json".to_owned()));
    headers
}

async fn assignment_count(p: &review::Prepared) -> i64 {
    let pool = p.system.holdings[0].raw();
    sqlx::query_scalar("SELECT count(*)::bigint FROM learning_assignments WHERE company_id='company'")
        .fetch_one(pool)
        .await
        .unwrap()
}

async fn assignment_status(p: &review::Prepared, id: &str) -> String {
    let pool = p.system.holdings[0].raw();
    sqlx::query_scalar("SELECT status FROM learning_assignments WHERE id=$1")
        .bind(id)
        .fetch_one(pool)
        .await
        .unwrap()
}

async fn remove_grant(p: &review::Prepared) {
    let pool = p.system.holdings[0].raw();
    let now = p.system.scenario.clock.now().get();
    let mut tx = pool.begin().await.unwrap();
    let before: serde_json::Value = sqlx::query_scalar(
        "SELECT jsonb_build_object('companyId',company_id,'packageId',package_id,'packageVersion',package_version,'state',state,'startsAt',starts_at,'endsAt',ends_at,'version',version,'reason',reason,'evidence',evidence) \
         FROM company_package_grants WHERE company_id='company' AND package_id='learn'",
    )
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    sqlx::query(
        "UPDATE company_package_grants SET state='inactive',version=version+1,updated_at=$1 WHERE company_id='company' AND package_id='learn'",
    )
    .bind(now)
    .execute(&mut *tx)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO company_package_grant_events(id,company_id,package_id,actor_id,request_hash,before_json,after_json,created_at) \
         SELECT 'learn-enforced-remove-purchase',company_id,package_id,'fixture-a','synthetic-remove-request',$1, \
         jsonb_build_object('companyId',company_id,'packageId',package_id,'packageVersion',package_version,'state',state,'startsAt',starts_at,'endsAt',ends_at,'version',version,'reason',reason,'evidence',evidence),$2 \
         FROM company_package_grants WHERE company_id='company' AND package_id='learn'",
    )
    .bind(before)
    .bind(now)
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
}

async fn create_published_course(
    addr: std::net::SocketAddr,
    maker: &str,
    reviewer: &str,
    prefix: &str,
) -> String {
    let create_body = serde_json::json!({
        "title": "Purchase matrix course",
        "description": "Published source for purchase mode matrix.",
        "provider": "Internal academy",
        "durationMinutes": 30,
        "requiredFor": "equipment_operator"
    })
    .to_string();
    let (status, created) = call(
        addr,
        "POST",
        "/api/v1/holdings/acme/learning/courses",
        chdrs(maker, "finance-fixture-a", "4", &format!("{prefix}-create")),
        Some(create_body),
    )
    .await;
    assert_eq!(status, 200, "{created}");
    let cid = created["data"]["id"].as_str().expect("course id").to_owned();
    let publish_body = serde_json::json!({
        "action": "publish",
        "expectedVersion": 1,
        "reason": "Independent reviewer checked the current course source"
    })
    .to_string();
    let (status, published) = call(
        addr,
        "POST",
        &format!("/api/v1/holdings/acme/learning/courses/{cid}"),
        chdrs(reviewer, "finance-fixture-b", "3", &format!("{prefix}-publish")),
        Some(publish_body),
    )
    .await;
    assert_eq!(status, 200, "{published}");
    assert_eq!(published["data"]["status"], "published", "{published}");
    assert_eq!(published["data"]["version"], 2, "{published}");
    cid
}

async fn enroll(
    addr: std::net::SocketAddr,
    reviewer: &str,
    cid: &str,
    key: &str,
) -> (u16, serde_json::Value) {
    let body = serde_json::json!({
        "courseId": cid,
        "courseVersion": 2,
        "learnerId": "fixture-a",
        "dueDate": "2026-11-30",
        "reason": "Required before operating production equipment"
    })
    .to_string();
    call(
        addr,
        "POST",
        "/api/v1/holdings/acme/learning/assignments",
        chdrs(reviewer, "finance-fixture-b", "3", key),
        Some(body),
    )
    .await
}

async fn start_assignment(
    addr: std::net::SocketAddr,
    maker: &str,
    aid: &str,
    key: &str,
) -> (u16, serde_json::Value) {
    let body = serde_json::json!({
        "action": "start",
        "expectedVersion": 1,
        "reason": "Learner opened the assigned course"
    })
    .to_string();
    call(
        addr,
        "POST",
        &format!("/api/v1/holdings/acme/learning/assignments/{aid}"),
        chdrs(maker, "finance-fixture-a", "4", key),
        Some(body),
    )
    .await
}

async fn matrix_setup(system: review::account::System) -> (review::Prepared, std::net::SocketAddr, String, String) {
    let p = review::setup_with_finance(system, false).await;
    grant(
        &p,
        2,
        &[
            "records.read",
            "records.write",
            "records.review",
            "module.learning.read",
        ],
        4,
    )
    .await;
    seed_org(&p).await;
    let addr = serve(router(&p)).await;
    let maker = p.maker_token.expose().to_owned();
    let reviewer = p.reviewer_token.expose().to_owned();
    (p, addr, maker, reviewer)
}

#[tokio::test]
async fn enforced_blocks_unpurchased_enroll_and_start() {
    assert_eq!(
        std::env::var("ERPX_LEARNING_PACKAGE_ENFORCEMENT").unwrap(),
        "enforced"
    );
    assert_eq!(std::env::var("ERPX_ENVIRONMENT").unwrap(), "local");
    review::account::with_system(|system| async move {
        let (p, addr, maker, reviewer) = matrix_setup(system).await;
        insert_grant(&p).await;
        let cid = create_published_course(addr, &maker, &reviewer, "learn-matrix-enforced").await;
        let (status, assigned) = enroll(addr, &reviewer, &cid, "learn-matrix-enrolled-1").await;
        assert_eq!(status, 200, "{assigned}");
        assert_eq!(assigned["data"]["status"], "assigned", "{assigned}");
        assert_eq!(assigned["data"]["version"], 1, "{assigned}");
        let aid = assigned["data"]["id"]
            .as_str()
            .expect("assignment id")
            .to_owned();
        assert_eq!(assignment_count(&p).await, 1);
        remove_grant(&p).await;
        let (status, denied_enroll) =
            enroll(addr, &reviewer, &cid, "learn-matrix-enroll-denied-1").await;
        assert_eq!(status, 403, "{denied_enroll}");
        assert_eq!(
            denied_enroll["error"]["code"], "LEARNING_PURCHASE_REQUIRED",
            "{denied_enroll}"
        );
        assert_eq!(assignment_count(&p).await, 1);
        let (status, denied_start) =
            start_assignment(addr, &maker, &aid, "learn-matrix-start-denied-1").await;
        assert_eq!(status, 403, "{denied_start}");
        assert_eq!(
            denied_start["error"]["code"], "LEARNING_PURCHASE_REQUIRED",
            "{denied_start}"
        );
        assert_eq!(assignment_status(&p, &aid).await, "assigned");
    })
    .await;
}

#[tokio::test]
async fn disabled_admits_enroll_and_start_without_grant() {
    let mode = std::env::var("ERPX_LEARNING_PACKAGE_ENFORCEMENT").unwrap_or_default();
    assert!(mode.is_empty() || mode == "disabled", "{mode}");
    assert_eq!(std::env::var("ERPX_ENVIRONMENT").unwrap(), "local");
    review::account::with_system(|system| async move {
        let (p, addr, maker, reviewer) = matrix_setup(system).await;
        let cid = create_published_course(addr, &maker, &reviewer, "learn-matrix-disabled").await;
        let (status, assigned) = enroll(addr, &reviewer, &cid, "learn-matrix-disabled-enroll").await;
        assert_eq!(status, 200, "{assigned}");
        let aid = assigned["data"]["id"]
            .as_str()
            .expect("assignment id")
            .to_owned();
        let (status, started) =
            start_assignment(addr, &maker, &aid, "learn-matrix-disabled-start").await;
        assert_eq!(status, 200, "{started}");
        assert_eq!(started["data"]["status"], "in_progress", "{started}");
        assert_eq!(assignment_status(&p, &aid).await, "in_progress");
        let (status, workspace) = call(
            addr,
            "GET",
            "/api/v1/holdings/acme/learning/workspace",
            hdrs(&maker, "finance-fixture-a", "4", None),
            None,
        )
        .await;
        assert_eq!(status, 200, "{workspace}");
        assert!(workspace["data"]["purchases"].is_null(), "{workspace}");
    })
    .await;
}

#[tokio::test]
async fn shadow_admits_enroll_and_start_without_grant() {
    assert_eq!(
        std::env::var("ERPX_LEARNING_PACKAGE_ENFORCEMENT").unwrap(),
        "shadow"
    );
    assert_eq!(std::env::var("ERPX_ENVIRONMENT").unwrap(), "local");
    review::account::with_system(|system| async move {
        let (p, addr, maker, reviewer) = matrix_setup(system).await;
        let cid = create_published_course(addr, &maker, &reviewer, "learn-matrix-shadow").await;
        let (status, assigned) = enroll(addr, &reviewer, &cid, "learn-matrix-shadow-enroll").await;
        assert_eq!(status, 200, "{assigned}");
        let aid = assigned["data"]["id"]
            .as_str()
            .expect("assignment id")
            .to_owned();
        let (status, started) =
            start_assignment(addr, &maker, &aid, "learn-matrix-shadow-start").await;
        assert_eq!(status, 200, "{started}");
        assert_eq!(started["data"]["status"], "in_progress", "{started}");
        assert_eq!(assignment_status(&p, &aid).await, "in_progress");
        let (status, workspace) = call(
            addr,
            "GET",
            "/api/v1/holdings/acme/learning/workspace",
            hdrs(&maker, "finance-fixture-a", "4", None),
            None,
        )
        .await;
        assert_eq!(status, 200, "{workspace}");
        assert_eq!(
            workspace["data"]["purchases"]["learn.courses"]["newWork"], true,
            "{workspace}"
        );
        assert_eq!(
            workspace["data"]["purchases"]["learn.assignments"]["settleExisting"], true,
            "{workspace}"
        );
    })
    .await;
}
