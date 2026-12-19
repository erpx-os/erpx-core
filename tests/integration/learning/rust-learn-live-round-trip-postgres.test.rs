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

async fn seed(p: &review::Prepared) {
    let pool = p.system.holdings[0].raw();
    let now = p.system.scenario.clock.now().get();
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
         SELECT 'learn-live-purchase',company_id,package_id,'fixture-a','synthetic-request',NULL, \
         jsonb_build_object('companyId',company_id,'packageId',package_id,'packageVersion',package_version,'state',state,'startsAt',starts_at,'endsAt',ends_at,'version',version,'reason',reason,'evidence',evidence),$1 \
         FROM company_package_grants WHERE company_id='company' AND package_id='learn'",
    )
    .bind(now)
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
}

fn find<'a>(rows: &'a [serde_json::Value], id: &str) -> Option<&'a serde_json::Value> {
    rows.iter().find(|row| row["id"] == id)
}

#[tokio::test]
async fn learn_live_course_assignment_completion_round_trip_and_denied_role() {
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
        seed(&p).await;
        let addr = serve(router(&p)).await;
        let pool = p.system.holdings[0].raw();
        let maker = p.maker_token.expose();
        let reviewer = p.reviewer_token.expose();

        let course_body = serde_json::json!({
            "title": "Live equipment safety",
            "description": "Practical operating and emergency-stop procedure.",
            "provider": "Internal academy",
            "durationMinutes": 90,
            "requiredFor": "equipment_operator"
        })
        .to_string();
        let mut ch = hdrs(&maker, "finance-fixture-a", "4", Some("learn-live-course-1"));
        ch.push((
            "content-type".to_owned(),
            "application/json".to_owned(),
        ));
        let (status, created) = call(
            addr,
            "POST",
            "/api/v1/holdings/acme/learning/courses",
            ch,
            Some(course_body.clone()),
        )
        .await;
        assert_eq!(status, 200, "{created}");
        let cid = created["data"]["id"].as_str().expect("course id").to_owned();
        assert_eq!(created["data"]["status"], "draft", "{created}");
        assert_eq!(created["data"]["version"], 1, "{created}");
        assert_eq!(created["context"]["userId"], "fixture-a", "{created}");

        let mut rh = hdrs(&maker, "finance-fixture-a", "4", Some("learn-live-course-1"));
        rh.push((
            "content-type".to_owned(),
            "application/json".to_owned(),
        ));
        let (status, replay) = call(
            addr,
            "POST",
            "/api/v1/holdings/acme/learning/courses",
            rh,
            Some(course_body),
        )
        .await;
        assert_eq!(status, 200, "{replay}");
        assert_eq!(replay["data"], created["data"], "{replay}");

        let publish_body = serde_json::json!({
            "action": "publish",
            "expectedVersion": 1,
            "reason": "Independent reviewer checked the current course source"
        })
        .to_string();
        let mut sh = hdrs(
            &maker,
            "finance-fixture-a",
            "4",
            Some("learn-live-self-publish"),
        );
        sh.push((
            "content-type".to_owned(),
            "application/json".to_owned(),
        ));
        let (status, self_published) = call(
            addr,
            "POST",
            &format!("/api/v1/holdings/acme/learning/courses/{cid}"),
            sh,
            Some(publish_body.clone()),
        )
        .await;
        assert_eq!(status, 403, "{self_published}");
        assert_eq!(
            self_published["error"]["code"], "LEARNING_REVIEW_REQUIRED",
            "{self_published}"
        );

        let (status, draft) = call(
            addr,
            "GET",
            &format!("/api/v1/holdings/acme/learning/courses/{cid}"),
            hdrs(&maker, "finance-fixture-a", "4", None),
            None,
        )
        .await;
        assert_eq!(status, 200, "{draft}");
        assert_eq!(draft["data"]["status"], "draft", "{draft}");
        assert_eq!(draft["data"]["version"], 1, "{draft}");

        let mut ph = hdrs(
            &reviewer,
            "finance-fixture-b",
            "3",
            Some("learn-live-publish-1"),
        );
        ph.push((
            "content-type".to_owned(),
            "application/json".to_owned(),
        ));
        let (status, published) = call(
            addr,
            "POST",
            &format!("/api/v1/holdings/acme/learning/courses/{cid}"),
            ph,
            Some(publish_body),
        )
        .await;
        assert_eq!(status, 200, "{published}");
        assert_eq!(published["data"]["id"], cid, "{published}");
        assert_eq!(published["data"]["status"], "published", "{published}");
        assert_eq!(published["data"]["version"], 2, "{published}");
        assert_eq!(published["context"]["userId"], "fixture-b", "{published}");

        let assign_body = serde_json::json!({
            "courseId": cid,
            "courseVersion": 2,
            "learnerId": "fixture-a",
            "dueDate": "2026-11-30",
            "reason": "Required before operating production equipment"
        })
        .to_string();
        let mut ah = hdrs(
            &reviewer,
            "finance-fixture-b",
            "3",
            Some("learn-live-assign-1"),
        );
        ah.push((
            "content-type".to_owned(),
            "application/json".to_owned(),
        ));
        let (status, assigned) = call(
            addr,
            "POST",
            "/api/v1/holdings/acme/learning/assignments",
            ah,
            Some(assign_body),
        )
        .await;
        assert_eq!(status, 200, "{assigned}");
        let aid = assigned["data"]["id"]
            .as_str()
            .expect("assignment id")
            .to_owned();
        assert_eq!(assigned["data"]["status"], "assigned", "{assigned}");
        assert_eq!(assigned["data"]["version"], 1, "{assigned}");

        let start_body = serde_json::json!({
            "action": "start",
            "expectedVersion": 1,
            "reason": "Learner opened the assigned course"
        })
        .to_string();
        let mut sth = hdrs(&maker, "finance-fixture-a", "4", Some("learn-live-start-1"));
        sth.push((
            "content-type".to_owned(),
            "application/json".to_owned(),
        ));
        let (status, started) = call(
            addr,
            "POST",
            &format!("/api/v1/holdings/acme/learning/assignments/{aid}"),
            sth,
            Some(start_body),
        )
        .await;
        assert_eq!(status, 200, "{started}");
        assert_eq!(started["data"]["status"], "in_progress", "{started}");
        assert_eq!(started["data"]["version"], 2, "{started}");

        let complete_body = serde_json::json!({
            "action": "complete",
            "expectedVersion": 2,
            "reason": "Course and assessment completed",
            "attendance": "attended",
            "scoreBps": 9500,
            "evidence": "Provider result SIM-9500 and observed practical check",
            "certificateValidFrom": "2026-11-04",
            "certificateExpiresOn": "2028-11-04"
        })
        .to_string();
        let mut cph = hdrs(
            &maker,
            "finance-fixture-a",
            "4",
            Some("learn-live-complete-1"),
        );
        cph.push((
            "content-type".to_owned(),
            "application/json".to_owned(),
        ));
        let (status, completed) = call(
            addr,
            "POST",
            &format!("/api/v1/holdings/acme/learning/assignments/{aid}"),
            cph,
            Some(complete_body),
        )
        .await;
        assert_eq!(status, 200, "{completed}");
        assert_eq!(completed["data"]["status"], "completed", "{completed}");
        assert_eq!(completed["data"]["version"], 3, "{completed}");

        let (status, workspace) = call(
            addr,
            "GET",
            "/api/v1/holdings/acme/learning/workspace",
            hdrs(&maker, "finance-fixture-a", "4", None),
            None,
        )
        .await;
        assert_eq!(status, 200, "{workspace}");
        let courses = workspace["data"]["courses"].as_array().expect("courses");
        let course = find(courses, &cid).expect("course reread");
        assert_eq!(course["status"], "published", "{course}");
        assert_eq!(course["version"], 2, "{course}");
        assert_eq!(course["title"], "Live equipment safety", "{course}");
        let assignments = workspace["data"]["assignments"]
            .as_array()
            .expect("assignments");
        let row = find(assignments, &aid).expect("assignment reread");
        assert_eq!(row["status"], "completed", "{row}");
        assert_eq!(row["version"], 3, "{row}");
        assert_eq!(row["learner_id"], "fixture-a", "{row}");

        let (status, detail) = call(
            addr,
            "GET",
            &format!("/api/v1/holdings/acme/learning/assignments/{aid}"),
            hdrs(&maker, "finance-fixture-a", "4", None),
            None,
        )
        .await;
        assert_eq!(status, 200, "{detail}");
        assert_eq!(detail["data"]["assignment"]["status"], "completed", "{detail}");
        assert_eq!(detail["data"]["assignment"]["score_bps"], 9500, "{detail}");
        let history = detail["data"]["history"].as_array().expect("history");
        assert_eq!(history.len(), 3, "{detail}");
        assert_eq!(history[1]["action"], "start", "{detail}");
        assert_eq!(history[2]["action"], "complete", "{detail}");
        assert_eq!(history[2]["status"], "completed", "{detail}");
        assert_eq!(
            detail["data"]["certificate"]["valid_from"], "2026-11-04",
            "{detail}"
        );
        assert_eq!(
            detail["data"]["certificate"]["expires_on"], "2028-11-04",
            "{detail}"
        );
        assert_eq!(
            detail["data"]["handoff"]["eligibility_code"],
            detail["data"]["certificate"]["eligibility_code"],
            "{detail}"
        );

        let course_row: (String, String, String, i64) = sqlx::query_as(
            "SELECT status,created_by,reviewed_by,version FROM learning_courses WHERE id=$1 AND company_id='company'",
        )
        .bind(&cid)
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(
            course_row,
            (
                "published".into(),
                "fixture-a".into(),
                "fixture-b".into(),
                2
            )
        );
        let assignment_row: (String, String, i64, i64, String, String) = sqlx::query_as(
            "SELECT status,attendance,score_bps,version,branch_id,department_id FROM learning_assignments WHERE id=$1",
        )
        .bind(&aid)
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(
            assignment_row,
            (
                "completed".into(),
                "attended".into(),
                9500,
                3,
                "branch".into(),
                "department".into()
            )
        );
        let counts: (i64, i64, i64, i64) = sqlx::query_as(
            "SELECT (SELECT count(*)::bigint FROM learning_course_events WHERE course_id=$1),\
             (SELECT count(*)::bigint FROM learning_assignment_events WHERE assignment_id=$2),\
             (SELECT count(*)::bigint FROM learning_certificates WHERE assignment_id=$2),\
             (SELECT count(*)::bigint FROM learning_eligibility_handoffs WHERE assignment_id=$2)",
        )
        .bind(&cid)
        .bind(&aid)
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(counts, (2, 3, 1, 1));

        grant(&p, 3, &["records.read", "module.learning.read"], 5).await;

        let denied_course = serde_json::json!({
            "title": "Denied live course",
            "description": "Denied live course description.",
            "provider": "Internal academy",
            "durationMinutes": 30,
            "requiredFor": null
        })
        .to_string();
        let mut dh = hdrs(&maker, "finance-fixture-a", "5", Some("learn-live-denied-course"));
        dh.push((
            "content-type".to_owned(),
            "application/json".to_owned(),
        ));
        let (status, denied) = call(
            addr,
            "POST",
            "/api/v1/holdings/acme/learning/courses",
            dh,
            Some(denied_course),
        )
        .await;
        assert_eq!(status, 403, "{denied}");

        let denied_assign = serde_json::json!({
            "courseId": cid,
            "courseVersion": 2,
            "learnerId": "fixture-a",
            "dueDate": "2026-11-30",
            "reason": "Required before operating production equipment"
        })
        .to_string();
        let mut dah = hdrs(
            &maker,
            "finance-fixture-a",
            "5",
            Some("learn-live-denied-assign"),
        );
        dah.push((
            "content-type".to_owned(),
            "application/json".to_owned(),
        ));
        let (status, denied_assignment) = call(
            addr,
            "POST",
            "/api/v1/holdings/acme/learning/assignments",
            dah,
            Some(denied_assign),
        )
        .await;
        assert_eq!(status, 403, "{denied_assignment}");

        let after: (i64, i64, i64) = sqlx::query_as(
            "SELECT (SELECT count(*)::bigint FROM learning_courses WHERE company_id='company'),\
             (SELECT count(*)::bigint FROM learning_assignments WHERE company_id='company'),\
             (SELECT count(*)::bigint FROM learning_certificates WHERE assignment_id=$1)",
        )
        .bind(&aid)
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(after, (1, 1, 1));

        let (status, workspace) = call(
            addr,
            "GET",
            "/api/v1/holdings/acme/learning/workspace",
            hdrs(&maker, "finance-fixture-a", "5", None),
            None,
        )
        .await;
        assert_eq!(status, 200, "{workspace}");
        let assignments = workspace["data"]["assignments"]
            .as_array()
            .expect("assignments");
        let row = find(assignments, &aid).expect("assignment reread after denial");
        assert_eq!(row["status"], "completed", "{row}");
        assert_eq!(row["version"], 3, "{row}");

        let bootstrap: Vec<(String, String)> = hdrs(&maker, "finance-fixture-a", "5", None)
            .into_iter()
            .filter(|(name, _)| !name.starts_with("x-erpx-context-"))
            .collect();
        let (status, bootstrapped) = call(
            addr,
            "GET",
            "/api/v1/holdings/acme/learning/workspace",
            bootstrap.clone(),
            None,
        )
        .await;
        assert_eq!(status, 200, "{bootstrapped}");
        assert_eq!(
            bootstrapped["context"]["userId"], "fixture-a",
            "{bootstrapped}"
        );
        let assignments = bootstrapped["data"]["assignments"]
            .as_array()
            .expect("assignments");
        let row = find(assignments, &aid).expect("bootstrap assignment reread");
        assert_eq!(row["status"], "completed", "{row}");
        let (status, bootstrapped_detail) = call(
            addr,
            "GET",
            &format!("/api/v1/holdings/acme/learning/assignments/{aid}"),
            bootstrap,
            None,
        )
        .await;
        assert_eq!(status, 200, "{bootstrapped_detail}");
        assert_eq!(
            bootstrapped_detail["data"]["assignment"]["status"], "completed",
            "{bootstrapped_detail}"
        );

        let mut wrong_rev = hdrs(&maker, "finance-fixture-a", "5", None);
        for (name, value) in &mut wrong_rev {
            if name == "x-erpx-context-revision" {
                *value = "6".to_owned();
            }
        }
        let (status, stale) = call(
            addr,
            "GET",
            "/api/v1/holdings/acme/learning/workspace",
            wrong_rev,
            None,
        )
        .await;
        assert_eq!(status, 409, "{stale}");
        assert_eq!(stale["error"]["code"], "WORK_CONTEXT_CHANGED", "{stale}");

        let mut forged = hdrs(&maker, "finance-fixture-a", "5", None);
        for (name, value) in &mut forged {
            if name == "x-erpx-context-company" {
                *value = "other-company".to_owned();
            }
        }
        let (status, forged_company) = call(
            addr,
            "GET",
            "/api/v1/holdings/acme/learning/workspace",
            forged,
            None,
        )
        .await;
        assert_eq!(status, 409, "{forged_company}");
        assert_eq!(
            forged_company["error"]["code"], "WORK_CONTEXT_CHANGED",
            "{forged_company}"
        );

        let partial: Vec<(String, String)> = hdrs(&maker, "finance-fixture-a", "5", None)
            .into_iter()
            .filter(|(name, _)| {
                name != "x-erpx-context-revision"
                    && name != "x-erpx-context-assignment-version"
            })
            .collect();
        let (status, partial_read) = call(
            addr,
            "GET",
            "/api/v1/holdings/acme/learning/workspace",
            partial,
            None,
        )
        .await;
        assert_eq!(status, 409, "{partial_read}");
        assert_eq!(
            partial_read["error"]["code"], "WORK_CONTEXT_CHANGED",
            "{partial_read}"
        );

        let stamp_body = serde_json::json!({
            "title": "Stamp rejected course",
            "description": "Stamp rejected course description.",
            "provider": "Internal academy",
            "durationMinutes": 30,
            "requiredFor": null
        })
        .to_string();
        let mut partial_write = hdrs(
            &maker,
            "finance-fixture-a",
            "5",
            Some("learn-live-partial-write"),
        );
        partial_write.retain(|(name, _)| name != "x-erpx-context-revision");
        partial_write.push((
            "content-type".to_owned(),
            "application/json".to_owned(),
        ));
        let (status, partial_stamp) = call(
            addr,
            "POST",
            "/api/v1/holdings/acme/learning/courses",
            partial_write,
            Some(stamp_body.clone()),
        )
        .await;
        assert_eq!(status, 409, "{partial_stamp}");
        assert_eq!(
            partial_stamp["error"]["code"], "WORK_CONTEXT_CHANGED",
            "{partial_stamp}"
        );

        let mut bootstrap_write: Vec<(String, String)> =
            hdrs(&maker, "finance-fixture-a", "5", Some("learn-live-bootstrap-write"))
                .into_iter()
                .filter(|(name, _)| !name.starts_with("x-erpx-context-"))
                .collect();
        bootstrap_write.push((
            "content-type".to_owned(),
            "application/json".to_owned(),
        ));
        let (status, unstamped) = call(
            addr,
            "POST",
            "/api/v1/holdings/acme/learning/courses",
            bootstrap_write,
            Some(stamp_body.clone()),
        )
        .await;
        assert_eq!(status, 409, "{unstamped}");
        assert_eq!(
            unstamped["error"]["code"], "WORK_CONTEXT_CHANGED",
            "{unstamped}"
        );

        let mut stale_write = hdrs(
            &maker,
            "finance-fixture-a",
            "5",
            Some("learn-live-stale-write"),
        );
        for (name, value) in &mut stale_write {
            if name == "x-erpx-context-revision" {
                *value = "6".to_owned();
            }
        }
        stale_write.push((
            "content-type".to_owned(),
            "application/json".to_owned(),
        ));
        let (status, stale_write_resp) = call(
            addr,
            "POST",
            "/api/v1/holdings/acme/learning/courses",
            stale_write,
            Some(stamp_body),
        )
        .await;
        assert_eq!(status, 409, "{stale_write_resp}");
        assert_eq!(
            stale_write_resp["error"]["code"], "WORK_CONTEXT_CHANGED",
            "{stale_write_resp}"
        );

        let courses_after: i64 = sqlx::query_scalar(
            "SELECT count(*)::bigint FROM learning_courses WHERE company_id='company'",
        )
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(courses_after, 1);
    })
    .await;
}
