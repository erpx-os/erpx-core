#![allow(dead_code)]
#[path = "../../support/finance/review-composition.rs"]
mod review;
use erpx_platform_composition::finance_journal_detail_http::FinanceJournalReadScopeHeaders;
use erpx_platform_composition::talent::{TalentBackend, TalentConfiguration, TalentService};
use erpx_platform_composition::talent_lifecycle::{
    TalentBackend as LifecycleBackend, TalentConfiguration as LifecycleConfiguration,
    TalentService as LifecycleService,
};
use erpx_platform_shared_server::public::{Clock, CompanyId, HoldingId};
use erpx_talent_server::public::requisition_http::{
    TalentRequisitionHttpTarget, talent_requisition_http_router,
};
use erpx_talent_server::public::talent_http::{
    TalentLifecycleHttpTarget, talent_lifecycle_http_router,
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

fn hdrs_company(
    token: &str,
    assignment: &str,
    assignment_version: &str,
    key: Option<&str>,
) -> Vec<(String, String)> {
    hdrs(token, assignment, assignment_version, key)
        .into_iter()
        .filter(|(name, _)| name != "x-erpx-workspace-branch")
        .collect()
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
    let requisitions = talent_requisition_http_router(vec![TalentRequisitionHttpTarget {
        host: "acme.example.test".into(),
        holding_slug: "acme".into(),
        origin: "https://acme.example.test".into(),
        backend,
    }])
    .unwrap();
    let lifecycle_service = Arc::new(LifecycleService::new(
        p.authorizer.clone(),
        LifecycleConfiguration::new(
            HoldingId::new("h001").unwrap(),
            CompanyId::new("company").unwrap(),
        ),
        p.system.scenario.clock.clone(),
    ));
    let lifecycle_backend = Arc::new(LifecycleBackend::new(
        Arc::new(review::account::fixture::account::policy()),
        Arc::new(FinanceJournalReadScopeHeaders),
        lifecycle_service,
    ));
    let lifecycle = talent_lifecycle_http_router(vec![TalentLifecycleHttpTarget {
        host: "acme.example.test".into(),
        holding_slug: "acme".into(),
        origin: "https://acme.example.test".into(),
        backend: lifecycle_backend,
    }])
    .unwrap();
    requisitions.merge(lifecycle)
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
                "legal.hold",
                "legal.hold.release",
                "people.manage",
                "legal.destroy",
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

        let draft_row: (String, String, String, String, i64, String, Option<String>, i64) =
            sqlx::query_as(
                "SELECT company_id,branch_id,job_title,status,version,created_by,reviewed_by,openings \
                 FROM talent_requisitions WHERE id=$1",
            )
            .bind(&id)
            .fetch_one(pool)
            .await
            .unwrap();
        assert_eq!(
            draft_row,
            (
                "company".into(),
                "branch".into(),
                "Service specialist".into(),
                "draft".into(),
                1,
                "fixture-a".into(),
                None,
                2,
            )
        );
        let draft_events: Vec<(i64, String, String)> = sqlx::query_as(
            "SELECT version,action,status FROM talent_requisition_events \
             WHERE requisition_id=$1 ORDER BY version",
        )
        .bind(&id)
        .fetch_all(pool)
        .await
        .unwrap();
        assert_eq!(
            draft_events,
            vec![(1, "create".into(), "draft".into())]
        );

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

        let candidate_body = serde_json::json!({
            "legalName": "  Anong Candidate  ",
            "email": " Anong@Example.TEST ",
            "phone": "0812345678",
            "consentEvidence": " Signed recruitment consent form ",
            "retentionUntil": "2027-01-01"
        })
        .to_string();
        let mut cch = hdrs(&maker, "finance-fixture-a", "4", Some("recruit-live-candidate-1"));
        json_headers(&mut cch);
        let (status, candidate) = call(
            addr,
            "POST",
            "/api/v1/holdings/acme/talent/candidates",
            cch,
            Some(candidate_body.clone()),
        )
        .await;
        assert_eq!(status, 200, "{candidate}");
        let candidate_id = candidate["data"]["id"]
            .as_str()
            .expect("candidate id")
            .to_owned();
        assert_eq!(
            candidate_id, "talent-candidate-recruit-live-candidate-1",
            "{candidate}"
        );
        assert_eq!(candidate["data"]["status"], "active", "{candidate}");
        assert_eq!(candidate["data"]["version"], 1, "{candidate}");
        assert_eq!(candidate["context"]["userId"], "fixture-a", "{candidate}");
        assert_eq!(candidate["context"]["branchId"], "branch", "{candidate}");

        let mut crh = hdrs(&maker, "finance-fixture-a", "4", Some("recruit-live-candidate-1"));
        json_headers(&mut crh);
        let (status, candidate_replay) = call(
            addr,
            "POST",
            "/api/v1/holdings/acme/talent/candidates",
            crh,
            Some(candidate_body),
        )
        .await;
        assert_eq!(status, 200, "{candidate_replay}");
        assert_eq!(
            candidate_replay["data"], candidate["data"],
            "{candidate_replay}"
        );

        let candidate_row: (String, String, String, Option<String>, String, String, String, i64) =
            sqlx::query_as(
                "SELECT company_id,legal_name,email,phone,consent_evidence,retention_until,status,version \
                 FROM talent_candidates WHERE id=$1",
            )
            .bind(&candidate_id)
            .fetch_one(pool)
            .await
            .unwrap();
        assert_eq!(
            candidate_row,
            (
                "company".into(),
                "Anong Candidate".into(),
                "anong@example.test".into(),
                Some("0812345678".into()),
                "Signed recruitment consent form".into(),
                "2027-01-01".into(),
                "active".into(),
                1,
            )
        );

        let foreign_body = serde_json::json!({
            "legalName": "Foreign Candidate",
            "email": "foreign@example.test",
            "consentEvidence": "Signed recruitment consent form",
            "retentionUntil": "2027-01-01"
        })
        .to_string();
        let mut fch = hdrs(&maker, "finance-fixture-a", "4", Some("recruit-live-candidate-2"));
        json_headers(&mut fch);
        let (status, foreign) = call(
            addr,
            "POST",
            "/api/v1/holdings/acme/talent/candidates",
            fch,
            Some(foreign_body),
        )
        .await;
        assert_eq!(status, 200, "{foreign}");
        let foreign_id = foreign["data"]["id"]
            .as_str()
            .expect("foreign candidate id")
            .to_owned();
        assert_eq!(
            foreign_id, "talent-candidate-recruit-live-candidate-2",
            "{foreign}"
        );

        sqlx::raw_sql(
            "INSERT INTO organization_nodes(id,kind,slug,display_name,parent_id,company_id,branch_id,status) \
             VALUES('other-company','company','other-company','Other Company',NULL,'other-company',NULL,'active') ON CONFLICT DO NOTHING",
        )
        .execute(pool)
        .await
        .unwrap();
        sqlx::raw_sql("ALTER TABLE talent_candidates DISABLE TRIGGER talent_guard")
            .execute(pool)
            .await
            .unwrap();
        sqlx::query("UPDATE talent_candidates SET company_id='other-company' WHERE id=$1")
            .bind(&foreign_id)
            .execute(pool)
            .await
            .unwrap();
        sqlx::raw_sql("ALTER TABLE talent_candidates ENABLE TRIGGER talent_guard")
            .execute(pool)
            .await
            .unwrap();

        let (status, foreign_read) = call(
            addr,
            "GET",
            &format!("/api/v1/holdings/acme/talent/candidates/{foreign_id}/privacy"),
            hdrs_company(&maker, "finance-fixture-a", "4", None),
            None,
        )
        .await;
        assert_eq!(status, 404, "{foreign_read}");
        assert_eq!(
            foreign_read["error"]["code"], "CANDIDATE_NOT_FOUND",
            "{foreign_read}"
        );

        let foreign_hold = serde_json::json!({
            "action": "hold",
            "expectedVersion": 1,
            "reason": "Independent privacy review recorded"
        })
        .to_string();
        let mut fhh = hdrs_company(
            &maker,
            "finance-fixture-a",
            "4",
            Some("recruit-live-foreign-hold"),
        );
        json_headers(&mut fhh);
        let (status, foreign_held) = call(
            addr,
            "POST",
            &format!("/api/v1/holdings/acme/talent/candidates/{foreign_id}/privacy"),
            fhh,
            Some(foreign_hold),
        )
        .await;
        assert_eq!(status, 404, "{foreign_held}");
        assert_eq!(
            foreign_held["error"]["code"], "CANDIDATE_NOT_FOUND",
            "{foreign_held}"
        );

        let foreign_application = serde_json::json!({
            "requisitionId": id,
            "requisitionVersion": 3,
            "candidateId": foreign_id,
            "ownerId": "fixture-a"
        })
        .to_string();
        let mut fah = hdrs(
            &maker,
            "finance-fixture-a",
            "4",
            Some("recruit-live-application-foreign"),
        );
        json_headers(&mut fah);
        let (status, blocked_application) = call(
            addr,
            "POST",
            "/api/v1/holdings/acme/talent/applications",
            fah,
            Some(foreign_application),
        )
        .await;
        assert_eq!(status, 409, "{blocked_application}");
        assert_eq!(
            blocked_application["error"]["code"], "TALENT_CANDIDATE_PROCESSING_BLOCKED",
            "{blocked_application}"
        );

        let (status, unknown_holding) = call(
            addr,
            "GET",
            "/api/v1/holdings/other/talent/workspace",
            hdrs(&maker, "finance-fixture-a", "4", None),
            None,
        )
        .await;
        assert_eq!(status, 404, "{unknown_holding}");

        let foreign_row: (String, String, bool, i64, i64) = sqlx::query_as(
            "SELECT (SELECT company_id FROM talent_candidates WHERE id=$1),\
             (SELECT status FROM talent_candidates WHERE id=$1),\
             (SELECT privacy_hold FROM talent_candidates WHERE id=$1),\
             (SELECT version::bigint FROM talent_candidates WHERE id=$1),\
             (SELECT count(*)::bigint FROM talent_candidate_privacy_events WHERE candidate_id=$1)",
        )
        .bind(&foreign_id)
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(
            foreign_row,
            ("other-company".into(), "active".into(), false, 1, 0)
        );
        let application_count: i64 =
            sqlx::query_scalar("SELECT count(*)::bigint FROM talent_applications")
                .fetch_one(pool)
                .await
                .unwrap();
        assert_eq!(application_count, 0);

        let stale_application = serde_json::json!({
            "requisitionId": id,
            "requisitionVersion": 2,
            "candidateId": candidate_id,
            "ownerId": "fixture-a"
        })
        .to_string();
        let mut sah2 = hdrs(
            &maker,
            "finance-fixture-a",
            "4",
            Some("recruit-live-application-stale"),
        );
        json_headers(&mut sah2);
        let (status, stale) = call(
            addr,
            "POST",
            "/api/v1/holdings/acme/talent/applications",
            sah2,
            Some(stale_application),
        )
        .await;
        assert_eq!(status, 409, "{stale}");
        assert_eq!(stale["error"]["code"], "TALENT_SOURCE_CHANGED", "{stale}");

        let application_body = serde_json::json!({
            "requisitionId": id,
            "requisitionVersion": 3,
            "candidateId": candidate_id,
            "ownerId": "fixture-a"
        })
        .to_string();
        let mut aph = hdrs(
            &maker,
            "finance-fixture-a",
            "4",
            Some("recruit-live-application-1"),
        );
        json_headers(&mut aph);
        let (status, application) = call(
            addr,
            "POST",
            "/api/v1/holdings/acme/talent/applications",
            aph,
            Some(application_body),
        )
        .await;
        assert_eq!(status, 200, "{application}");
        let application_id = application["data"]["id"]
            .as_str()
            .expect("application id")
            .to_owned();
        assert_eq!(
            application_id, "talent-application-recruit-live-application-1",
            "{application}"
        );
        assert_eq!(application["data"]["status"], "applied", "{application}");
        assert_eq!(application["data"]["version"], 1, "{application}");
        assert_eq!(application["context"]["userId"], "fixture-a", "{application}");

        let interview_body = serde_json::json!({
            "action": "interview",
            "expectedVersion": 1,
            "reason": "Schedule the interview",
            "interviewStartsAt": 1_800_003_600_000_i64,
            "interviewEndsAt": 1_800_007_200_000_i64
        })
        .to_string();
        let mut iph = hdrs(
            &maker,
            "finance-fixture-a",
            "4",
            Some("recruit-live-application-interview"),
        );
        json_headers(&mut iph);
        let (status, interviewed) = call(
            addr,
            "POST",
            &format!("/api/v1/holdings/acme/talent/applications/{application_id}"),
            iph,
            Some(interview_body),
        )
        .await;
        assert_eq!(status, 200, "{interviewed}");
        assert_eq!(interviewed["data"]["status"], "interview", "{interviewed}");
        assert_eq!(interviewed["data"]["version"], 2, "{interviewed}");

        let proposal_body = serde_json::json!({
            "applicationId": application_id,
            "applicationVersion": 2,
            "recommendation": "hire",
            "scoreBps": 8750,
            "evidence": "Strong interview evidence and verified references."
        })
        .to_string();
        let mut pph = hdrs(
            &maker,
            "finance-fixture-a",
            "4",
            Some("recruit-live-proposal-1"),
        );
        json_headers(&mut pph);
        let (status, proposal) = call(
            addr,
            "POST",
            "/api/v1/holdings/acme/talent/proposals",
            pph,
            Some(proposal_body),
        )
        .await;
        assert_eq!(status, 200, "{proposal}");
        let proposal_id = proposal["data"]["id"]
            .as_str()
            .expect("proposal id")
            .to_owned();
        assert_eq!(
            proposal_id, "talent-proposal-recruit-live-proposal-1",
            "{proposal}"
        );
        assert_eq!(proposal["data"]["status"], "submitted", "{proposal}");
        assert_eq!(proposal["data"]["version"], 1, "{proposal}");

        let accept_body = serde_json::json!({
            "action": "accept-proposal",
            "expectedVersion": 1,
            "reason": "Independent proposal review"
        })
        .to_string();
        let mut pah = hdrs(
            &reviewer,
            "finance-fixture-b",
            "3",
            Some("recruit-live-proposal-accept"),
        );
        json_headers(&mut pah);
        let (status, accepted) = call(
            addr,
            "POST",
            &format!("/api/v1/holdings/acme/talent/proposals/{proposal_id}"),
            pah,
            Some(accept_body),
        )
        .await;
        assert_eq!(status, 200, "{accepted}");
        assert_eq!(accepted["data"]["status"], "accepted", "{accepted}");
        assert_eq!(accepted["data"]["version"], 2, "{accepted}");
        assert_eq!(accepted["context"]["userId"], "fixture-b", "{accepted}");

        let select_body = serde_json::json!({
            "action": "select",
            "expectedVersion": 2,
            "reason": "Selection approved by the panel"
        })
        .to_string();
        let mut sph = hdrs(
            &maker,
            "finance-fixture-a",
            "4",
            Some("recruit-live-application-select"),
        );
        json_headers(&mut sph);
        let (status, selected) = call(
            addr,
            "POST",
            &format!("/api/v1/holdings/acme/talent/applications/{application_id}"),
            sph,
            Some(select_body),
        )
        .await;
        assert_eq!(status, 200, "{selected}");
        assert_eq!(selected["data"]["status"], "selected", "{selected}");
        assert_eq!(selected["data"]["version"], 3, "{selected}");

        let application_row: (String, String, String, String, String, i64) = sqlx::query_as(
            "SELECT company_id,requisition_id,candidate_id,status,owner_id,version \
             FROM talent_applications WHERE id=$1",
        )
        .bind(&application_id)
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(
            application_row,
            (
                "company".into(),
                id.clone(),
                candidate_id.clone(),
                "selected".into(),
                "fixture-a".into(),
                3,
            )
        );
        let application_events: Vec<(i64, String, String)> = sqlx::query_as(
            "SELECT version,action,status FROM talent_application_events \
             WHERE application_id=$1 ORDER BY version",
        )
        .bind(&application_id)
        .fetch_all(pool)
        .await
        .unwrap();
        assert_eq!(
            application_events,
            vec![
                (1, "apply".into(), "applied".into()),
                (2, "interview".into(), "interview".into()),
                (3, "select".into(), "selected".into()),
            ]
        );
        let proposal_row: (String, String, String, Option<String>, i64) = sqlx::query_as(
            "SELECT status,recommendation,submitted_by,reviewed_by,version \
             FROM talent_proposals WHERE id=$1",
        )
        .bind(&proposal_id)
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(
            proposal_row,
            (
                "accepted".into(),
                "hire".into(),
                "fixture-a".into(),
                Some("fixture-b".into()),
                2,
            )
        );

        let (status, branch_read) = call(
            addr,
            "GET",
            &format!("/api/v1/holdings/acme/talent/candidates/{candidate_id}/privacy"),
            hdrs(&maker, "finance-fixture-a", "4", None),
            None,
        )
        .await;
        assert_eq!(status, 403, "{branch_read}");
        assert_eq!(
            branch_read["error"]["code"], "COMPANY_HR_SCOPE_REQUIRED",
            "{branch_read}"
        );

        let branch_hold = serde_json::json!({
            "action": "hold",
            "expectedVersion": 1,
            "reason": "Independent privacy review recorded"
        })
        .to_string();
        let mut bhh = hdrs(
            &maker,
            "finance-fixture-a",
            "4",
            Some("recruit-live-privacy-branch-hold"),
        );
        json_headers(&mut bhh);
        let (status, branch_held) = call(
            addr,
            "POST",
            &format!("/api/v1/holdings/acme/talent/candidates/{candidate_id}/privacy"),
            bhh,
            Some(branch_hold),
        )
        .await;
        assert_eq!(status, 403, "{branch_held}");
        assert_eq!(
            branch_held["error"]["code"], "COMPANY_HR_SCOPE_REQUIRED",
            "{branch_held}"
        );
        let held_state: (i64, i64) = sqlx::query_as(
            "SELECT (SELECT version::bigint FROM talent_candidates WHERE id=$1),\
             (SELECT count(*)::bigint FROM talent_candidate_privacy_events WHERE candidate_id=$1)",
        )
        .bind(&candidate_id)
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(held_state, (1, 0));

        let hold_body = serde_json::json!({
            "action": "hold",
            "expectedVersion": 1,
            "reason": "Independent privacy review recorded"
        })
        .to_string();
        let mut hph = hdrs_company(
            &reviewer,
            "finance-fixture-b",
            "3",
            Some("recruit-live-privacy-hold"),
        );
        json_headers(&mut hph);
        let (status, held) = call(
            addr,
            "POST",
            &format!("/api/v1/holdings/acme/talent/candidates/{candidate_id}/privacy"),
            hph,
            Some(hold_body),
        )
        .await;
        assert_eq!(status, 200, "{held}");
        assert_eq!(held["data"]["id"], candidate_id, "{held}");
        assert_eq!(held["data"]["status"], "active", "{held}");
        assert_eq!(held["data"]["version"], 2, "{held}");
        assert_eq!(held["data"]["privacyHold"], true, "{held}");
        assert_eq!(held["context"]["userId"], "fixture-b", "{held}");
        assert_eq!(held["context"]["branchId"], serde_json::Value::Null, "{held}");

        let release_body = serde_json::json!({
            "action": "release",
            "expectedVersion": 2,
            "reason": "Independent privacy review recorded"
        })
        .to_string();
        let mut rph = hdrs_company(
            &reviewer,
            "finance-fixture-b",
            "3",
            Some("recruit-live-privacy-release"),
        );
        json_headers(&mut rph);
        let (status, released) = call(
            addr,
            "POST",
            &format!("/api/v1/holdings/acme/talent/candidates/{candidate_id}/privacy"),
            rph,
            Some(release_body),
        )
        .await;
        assert_eq!(status, 200, "{released}");
        assert_eq!(released["data"]["version"], 3, "{released}");
        assert_eq!(released["data"]["privacyHold"], false, "{released}");

        let stale_hold = serde_json::json!({
            "action": "hold",
            "expectedVersion": 1,
            "reason": "Independent privacy review recorded"
        })
        .to_string();
        let mut sph2 = hdrs_company(
            &reviewer,
            "finance-fixture-b",
            "3",
            Some("recruit-live-privacy-stale-hold"),
        );
        json_headers(&mut sph2);
        let (status, stale_held) = call(
            addr,
            "POST",
            &format!("/api/v1/holdings/acme/talent/candidates/{candidate_id}/privacy"),
            sph2,
            Some(stale_hold),
        )
        .await;
        assert_eq!(status, 409, "{stale_held}");
        assert_eq!(
            stale_held["error"]["code"], "CANDIDATE_CHANGED",
            "{stale_held}"
        );

        let withdraw_body = serde_json::json!({
            "action": "withdraw",
            "expectedVersion": 3,
            "reason": "Independent privacy review recorded"
        })
        .to_string();
        let mut wph = hdrs_company(
            &maker,
            "finance-fixture-a",
            "4",
            Some("recruit-live-privacy-withdraw"),
        );
        json_headers(&mut wph);
        let (status, withdrawn) = call(
            addr,
            "POST",
            &format!("/api/v1/holdings/acme/talent/candidates/{candidate_id}/privacy"),
            wph,
            Some(withdraw_body),
        )
        .await;
        assert_eq!(status, 200, "{withdrawn}");
        assert_eq!(withdrawn["data"]["status"], "withdrawn", "{withdrawn}");
        assert_eq!(withdrawn["data"]["version"], 4, "{withdrawn}");
        assert_eq!(withdrawn["data"]["privacyHold"], false, "{withdrawn}");

        let erase_body = serde_json::json!({
            "action": "erase",
            "expectedVersion": 4,
            "reason": "Independent privacy review recorded"
        })
        .to_string();
        let mut eph = hdrs_company(
            &maker,
            "finance-fixture-a",
            "4",
            Some("recruit-live-privacy-erase-self"),
        );
        json_headers(&mut eph);
        let (status, self_erased) = call(
            addr,
            "POST",
            &format!("/api/v1/holdings/acme/talent/candidates/{candidate_id}/privacy"),
            eph,
            Some(erase_body.clone()),
        )
        .await;
        assert_eq!(status, 403, "{self_erased}");
        assert_eq!(self_erased["error"]["code"], "SELF_APPROVAL", "{self_erased}");
        let self_erase_state: (String, i64, i64) = sqlx::query_as(
            "SELECT (SELECT status FROM talent_candidates WHERE id=$1),\
             (SELECT version::bigint FROM talent_candidates WHERE id=$1),\
             (SELECT count(*)::bigint FROM talent_candidate_privacy_events WHERE candidate_id=$1)",
        )
        .bind(&candidate_id)
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(self_erase_state, ("withdrawn".into(), 4, 3));

        let mut eph2 = hdrs_company(
            &reviewer,
            "finance-fixture-b",
            "3",
            Some("recruit-live-privacy-erase"),
        );
        json_headers(&mut eph2);
        let (status, erased) = call(
            addr,
            "POST",
            &format!("/api/v1/holdings/acme/talent/candidates/{candidate_id}/privacy"),
            eph2,
            Some(erase_body),
        )
        .await;
        assert_eq!(status, 200, "{erased}");
        assert_eq!(erased["data"]["status"], "erased", "{erased}");
        assert_eq!(erased["data"]["version"], 5, "{erased}");
        assert_eq!(erased["data"]["privacyHold"], false, "{erased}");

        let (status, privacy_view) = call(
            addr,
            "GET",
            &format!("/api/v1/holdings/acme/talent/candidates/{candidate_id}/privacy"),
            hdrs_company(&maker, "finance-fixture-a", "4", None),
            None,
        )
        .await;
        assert_eq!(status, 200, "{privacy_view}");
        assert_eq!(privacy_view["data"]["candidate"]["id"], candidate_id, "{privacy_view}");
        assert_eq!(
            privacy_view["data"]["candidate"]["status"], "erased",
            "{privacy_view}"
        );
        assert_eq!(privacy_view["data"]["candidate"]["version"], 5, "{privacy_view}");
        assert_eq!(
            privacy_view["data"]["candidate"]["privacyHold"], false,
            "{privacy_view}"
        );
        let history = privacy_view["data"]["history"].as_array().expect("history");
        assert_eq!(history.len(), 4, "{privacy_view}");
        assert_eq!(history[0]["action"], "hold", "{privacy_view}");
        assert_eq!(history[0]["candidateVersion"], 2, "{privacy_view}");
        assert_eq!(history[1]["action"], "release", "{privacy_view}");
        assert_eq!(history[1]["candidateVersion"], 3, "{privacy_view}");
        assert_eq!(history[2]["action"], "withdraw", "{privacy_view}");
        assert_eq!(history[2]["candidateVersion"], 4, "{privacy_view}");
        assert_eq!(history[3]["action"], "erase", "{privacy_view}");
        assert_eq!(history[3]["candidateVersion"], 5, "{privacy_view}");

        let erased_row: (String, String, Option<String>, String, bool, Option<String>, i64) =
            sqlx::query_as(
                "SELECT legal_name,email,phone,status,privacy_hold,privacy_requested_by,version \
                 FROM talent_candidates WHERE id=$1",
            )
            .bind(&candidate_id)
            .fetch_one(pool)
            .await
            .unwrap();
        assert_eq!(
            erased_row,
            (
                "Erased recruitment contact".into(),
                format!("{candidate_id}@erased.invalid"),
                None,
                "erased".into(),
                false,
                Some("fixture-a".into()),
                5,
            )
        );
        let privacy_events: Vec<(String, i64, String)> = sqlx::query_as(
            "SELECT action,candidate_version,actor_id FROM talent_candidate_privacy_events \
             WHERE candidate_id=$1 ORDER BY candidate_version",
        )
        .bind(&candidate_id)
        .fetch_all(pool)
        .await
        .unwrap();
        assert_eq!(
            privacy_events,
            vec![
                ("hold".into(), 2, "fixture-b".into()),
                ("release".into(), 3, "fixture-b".into()),
                ("withdraw".into(), 4, "fixture-a".into()),
                ("erase".into(), 5, "fixture-b".into()),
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
        assert_eq!(
            denied["error"]["code"], "PERMISSION_REQUIRED",
            "{denied}"
        );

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
        assert_eq!(
            denied_close["error"]["code"], "PERMISSION_REQUIRED",
            "{denied_close}"
        );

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

        let denied_candidate = serde_json::json!({
            "legalName": "Denied Candidate",
            "email": "denied@example.test",
            "consentEvidence": "Signed recruitment consent form",
            "retentionUntil": "2027-01-01"
        })
        .to_string();
        let mut dch2 = hdrs(
            &maker,
            "finance-fixture-a",
            "5",
            Some("recruit-live-denied-candidate"),
        );
        json_headers(&mut dch2);
        let (status, denied_candidate_body) = call(
            addr,
            "POST",
            "/api/v1/holdings/acme/talent/candidates",
            dch2,
            Some(denied_candidate),
        )
        .await;
        assert_eq!(status, 403, "{denied_candidate_body}");
        assert_eq!(
            denied_candidate_body["error"]["code"], "PERMISSION_REQUIRED",
            "{denied_candidate_body}"
        );

        let denied_application = serde_json::json!({
            "requisitionId": id,
            "requisitionVersion": 3,
            "candidateId": candidate_id,
            "ownerId": "fixture-a"
        })
        .to_string();
        let mut dah = hdrs(
            &maker,
            "finance-fixture-a",
            "5",
            Some("recruit-live-denied-application"),
        );
        json_headers(&mut dah);
        let (status, denied_application_body) = call(
            addr,
            "POST",
            "/api/v1/holdings/acme/talent/applications",
            dah,
            Some(denied_application),
        )
        .await;
        assert_eq!(status, 403, "{denied_application_body}");
        assert_eq!(
            denied_application_body["error"]["code"], "PERMISSION_REQUIRED",
            "{denied_application_body}"
        );

        let denied_withdraw = serde_json::json!({
            "action": "withdraw",
            "expectedVersion": 3,
            "reason": "Denied withdrawal must not persist"
        })
        .to_string();
        let mut dwh = hdrs(
            &maker,
            "finance-fixture-a",
            "5",
            Some("recruit-live-denied-withdraw"),
        );
        json_headers(&mut dwh);
        let (status, denied_withdraw_body) = call(
            addr,
            "POST",
            &format!("/api/v1/holdings/acme/talent/applications/{application_id}"),
            dwh,
            Some(denied_withdraw),
        )
        .await;
        assert_eq!(status, 403, "{denied_withdraw_body}");
        assert_eq!(
            denied_withdraw_body["error"]["code"], "PERMISSION_REQUIRED",
            "{denied_withdraw_body}"
        );

        let denied_hold = serde_json::json!({
            "action": "hold",
            "expectedVersion": 1,
            "reason": "Independent privacy review recorded"
        })
        .to_string();
        let mut dhh = hdrs_company(
            &maker,
            "finance-fixture-a",
            "5",
            Some("recruit-live-denied-privacy-hold"),
        );
        json_headers(&mut dhh);
        let (status, denied_hold_body) = call(
            addr,
            "POST",
            &format!("/api/v1/holdings/acme/talent/candidates/{foreign_id}/privacy"),
            dhh,
            Some(denied_hold),
        )
        .await;
        assert_eq!(status, 403, "{denied_hold_body}");
        assert_eq!(
            denied_hold_body["error"]["code"], "CANDIDATE_PRIVACY_FORBIDDEN",
            "{denied_hold_body}"
        );

        let denied_counts: (i64, i64, String, i64, i64, i64, i64, i64, i64) =
            sqlx::query_as(
                "SELECT (SELECT count(*)::bigint FROM talent_candidates),\
             (SELECT count(*)::bigint FROM talent_applications),\
             (SELECT status FROM talent_applications WHERE id=$1),\
             (SELECT version::bigint FROM talent_applications WHERE id=$1),\
             (SELECT count(*)::bigint FROM talent_application_events WHERE application_id=$1),\
             (SELECT version::bigint FROM talent_candidates WHERE id=$2),\
             (SELECT count(*)::bigint FROM talent_candidate_privacy_events WHERE candidate_id=$2),\
             (SELECT count(*)::bigint FROM talent_candidates WHERE email='denied@example.test'),\
             (SELECT count(*)::bigint FROM talent_candidate_privacy_events WHERE candidate_id=$3)",
            )
            .bind(&application_id)
            .bind(&foreign_id)
            .bind(&candidate_id)
            .fetch_one(pool)
            .await
            .unwrap();
        assert_eq!(
            denied_counts,
            (2, 1, "selected".into(), 3, 3, 1, 0, 0, 4)
        );

        let (status, after_denied_detail) = call(
            addr,
            "GET",
            &format!("/api/v1/holdings/acme/talent/requisitions/{id}"),
            hdrs(&maker, "finance-fixture-a", "5", None),
            None,
        )
        .await;
        assert_eq!(status, 200, "{after_denied_detail}");
        assert_eq!(after_denied_detail["data"]["requisition"]["status"], "open", "{after_denied_detail}");
        assert_eq!(after_denied_detail["data"]["requisition"]["version"], 3, "{after_denied_detail}");
        assert_eq!(after_denied_detail["data"]["events"].as_array().unwrap().len(), 3, "{after_denied_detail}");

        let (status, after_denied_workspace) = call(
            addr,
            "GET",
            "/api/v1/holdings/acme/talent/requisitions",
            hdrs(&maker, "finance-fixture-a", "5", None),
            None,
        )
        .await;
        assert_eq!(status, 200, "{after_denied_workspace}");
        let after_rows = after_denied_workspace["data"]["requisitions"].as_array().expect("requisitions");
        assert_eq!(after_rows.len(), 1, "{after_denied_workspace}");
        assert_eq!(after_rows[0]["status"], "open", "{after_denied_workspace}");

        let (status, after_denied_privacy) = call(
            addr,
            "GET",
            &format!("/api/v1/holdings/acme/talent/candidates/{candidate_id}/privacy"),
            hdrs_company(&maker, "finance-fixture-a", "5", None),
            None,
        )
        .await;
        assert_eq!(status, 403, "{after_denied_privacy}");
        assert_eq!(
            after_denied_privacy["error"]["code"], "CANDIDATE_PRIVACY_FORBIDDEN",
            "{after_denied_privacy}"
        );
    })
    .await;
}

async fn stock_session(
    p: &review::Prepared,
    email: &str,
    user: &str,
    role: &str,
    assignment: &str,
) -> (String, Vec<String>) {
    let pool = p.system.holdings[0].raw();
    let text: String = sqlx::query_scalar(
        "SELECT v.permissions_json::text FROM iam_roles r \
         JOIN iam_role_revisions v ON v.company_id=r.company_id AND v.role_id=r.id AND v.revision=r.published_revision \
         WHERE r.company_id='*' AND r.id=$1",
    )
    .bind(role)
    .fetch_one(pool)
    .await
    .unwrap();
    let perms: Vec<String> = serde_json::from_str(&text).unwrap();
    let mut modules: Vec<String> = Vec::new();
    for perm in &perms {
        if let Some(rest) = perm.strip_prefix("module.") {
            let name = rest.split('.').next().unwrap_or(rest);
            if !name.is_empty() && !modules.iter().any(|seen| seen == name) {
                modules.push(name.to_owned());
            }
        }
    }
    let central = review::account::login(&p.system, email, None).await;
    let child = review::account::child(&p.system, &central, review::account::ACME).await;
    let now = p.system.scenario.clock.now().get();
    sqlx::query(
        "INSERT INTO assignments(id,user_id,role,modules_json,company_id,valid_from,valid_until,version,scope_kind) \
         VALUES($1,$2,$3,$4,'company',$5,$6,3,'holding')",
    )
    .bind(assignment)
    .bind(user)
    .bind(role)
    .bind(serde_json::to_string(&modules).unwrap())
    .bind(now - 1000)
    .bind(child.result.expires_at)
    .execute(pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO active_work_contexts(session_id,user_id,company_id,assignment_id,assignment_version,revision,expires_at,updated_at) \
         VALUES($1,$2,'company',$3,3,7,$4,$5)",
    )
    .bind(&child.result.session_id)
    .bind(user)
    .bind(assignment)
    .bind(child.result.expires_at)
    .bind(now)
    .execute(pool)
    .await
    .unwrap();
    (child.token.expose().to_owned(), perms)
}

#[tokio::test]
async fn recruit_live_stock_role_round_trip_and_denied_control() {
    review::account::with_system(|system| async move {
        let p = review::setup_with_finance(system, false).await;
        seed(&p).await;
        let pool = p.system.holdings[0].raw();
        let (pm, pm_perms) = stock_session(
            &p,
            "a@example.test",
            "fixture-a",
            "people_manager",
            "finance-fixture-a-stock",
        )
        .await;
        assert!(pm_perms.iter().any(|x| x == "module.talent.read"), "{pm_perms:?}");
        assert!(pm_perms.iter().any(|x| x == "records.read"), "{pm_perms:?}");
        assert!(pm_perms.iter().any(|x| x == "records.write"), "{pm_perms:?}");
        assert!(pm_perms.iter().any(|x| x == "records.review"), "{pm_perms:?}");
        let (emp, emp_perms) = stock_session(
            &p,
            "b@example.test",
            "fixture-b",
            "employee",
            "finance-fixture-b-stock",
        )
        .await;
        assert!(emp_perms.iter().any(|x| x == "records.read"), "{emp_perms:?}");
        assert!(emp_perms.iter().any(|x| x == "records.write"), "{emp_perms:?}");
        assert!(!emp_perms.iter().any(|x| x == "module.talent.read"), "{emp_perms:?}");
        let addr = serve(router(&p)).await;

        let create_body = serde_json::json!({
            "jobTitle": "Stock role specialist",
            "openings": 1,
            "targetStartDate": "2027-02-01",
            "description": "Created through the built-in people manager role."
        })
        .to_string();
        let mut ch = hdrs(&pm, "finance-fixture-a-stock", "3", Some("recruit-live-stock-create"));
        json_headers(&mut ch);
        let (status, created) = call(
            addr,
            "POST",
            "/api/v1/holdings/acme/talent/requisitions",
            ch,
            Some(create_body),
        )
        .await;
        assert_eq!(status, 200, "{created}");
        let id = created["data"]["id"].as_str().expect("requisition id").to_owned();
        assert_eq!(id, "talent-req-recruit-live-stock-create", "{created}");
        assert_eq!(created["data"]["status"], "draft", "{created}");
        assert_eq!(created["data"]["version"], 1, "{created}");
        assert_eq!(created["context"]["userId"], "fixture-a", "{created}");
        assert_eq!(created["context"]["branchId"], "branch", "{created}");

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
                "Stock role specialist".into(),
                "draft".into(),
                1,
                "fixture-a".into(),
                None,
                1,
            )
        );

        let (status, detail) = call(
            addr,
            "GET",
            &format!("/api/v1/holdings/acme/talent/requisitions/{id}"),
            hdrs(&pm, "finance-fixture-a-stock", "3", None),
            None,
        )
        .await;
        assert_eq!(status, 200, "{detail}");
        assert_eq!(detail["data"]["requisition"]["id"], id, "{detail}");
        assert_eq!(detail["data"]["requisition"]["status"], "draft", "{detail}");

        let (status, workspace) = call(
            addr,
            "GET",
            "/api/v1/holdings/acme/talent/requisitions",
            hdrs(&pm, "finance-fixture-a-stock", "3", None),
            None,
        )
        .await;
        assert_eq!(status, 200, "{workspace}");
        let rows = workspace["data"]["requisitions"].as_array().expect("requisitions");
        assert_eq!(rows.len(), 1, "{workspace}");
        assert_eq!(rows[0]["id"], id, "{workspace}");

        let denied_body = serde_json::json!({
            "jobTitle": "Denied stock specialist",
            "openings": 1,
            "targetStartDate": "2027-03-01",
            "description": "This write must be rejected."
        })
        .to_string();
        let mut dh = hdrs(
            &emp,
            "finance-fixture-b-stock",
            "3",
            Some("recruit-live-stock-denied-create"),
        );
        json_headers(&mut dh);
        let (status, denied) = call(
            addr,
            "POST",
            "/api/v1/holdings/acme/talent/requisitions",
            dh,
            Some(denied_body),
        )
        .await;
        assert_eq!(status, 403, "{denied}");
        assert_eq!(denied["error"]["code"], "MODULE_UNAVAILABLE", "{denied}");

        let (status, denied_read) = call(
            addr,
            "GET",
            "/api/v1/holdings/acme/talent/requisitions",
            hdrs(&emp, "finance-fixture-b-stock", "3", None),
            None,
        )
        .await;
        assert_eq!(status, 403, "{denied_read}");
        assert_eq!(
            denied_read["error"]["code"], "MODULE_UNAVAILABLE",
            "{denied_read}"
        );

        let after: (i64, i64, i64, i64) = sqlx::query_as(
            "SELECT (SELECT count(*)::bigint FROM talent_requisitions WHERE company_id='company'),\
             (SELECT count(*)::bigint FROM talent_requisitions WHERE id='talent-req-recruit-live-stock-denied-create'),\
             (SELECT count(*)::bigint FROM talent_requisition_events WHERE requisition_id=$1),\
             (SELECT count(*)::bigint FROM talent_candidates)",
        )
        .bind(&id)
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(after, (1, 0, 1, 0));
    })
    .await;
}

#[tokio::test]
async fn recruit_live_enforced_create_denied_without_package() {
    assert_eq!(
        std::env::var("ERPX_TALENT_PACKAGE_ENFORCEMENT").as_deref(),
        Ok("enforced")
    );
    assert_eq!(
        std::env::var("ERPX_ENVIRONMENT").as_deref(),
        Ok("development")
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
                "module.talent.read",
                "legal.hold",
                "legal.hold.release",
                "people.manage",
                "legal.destroy",
            ],
            4,
        )
        .await;
        seed(&p).await;
        let addr = serve(router(&p)).await;
        let pool = p.system.holdings[0].raw();
        let maker = p.maker_token.expose();

        let denied_candidate = serde_json::json!({
            "legalName": "Enforced Denied Candidate",
            "email": "enforced-denied@example.test",
            "consentEvidence": "Signed recruitment consent form",
            "retentionUntil": "2027-01-01"
        })
        .to_string();
        let mut ch = hdrs(
            &maker,
            "finance-fixture-a",
            "4",
            Some("recruit-live-enforced-candidate"),
        );
        json_headers(&mut ch);
        let (status, denied_candidate_body) = call(
            addr,
            "POST",
            "/api/v1/holdings/acme/talent/candidates",
            ch,
            Some(denied_candidate),
        )
        .await;
        assert_eq!(status, 403, "{denied_candidate_body}");
        assert_eq!(
            denied_candidate_body["error"]["code"], "PACKAGE_REQUIRED",
            "{denied_candidate_body}"
        );

        let denied_application = serde_json::json!({
            "requisitionId": "talent-req-1",
            "requisitionVersion": 1,
            "candidateId": "talent-candidate-1",
            "ownerId": "fixture-a"
        })
        .to_string();
        let mut ah = hdrs(
            &maker,
            "finance-fixture-a",
            "4",
            Some("recruit-live-enforced-application"),
        );
        json_headers(&mut ah);
        let (status, denied_application_body) = call(
            addr,
            "POST",
            "/api/v1/holdings/acme/talent/applications",
            ah,
            Some(denied_application),
        )
        .await;
        assert_eq!(status, 403, "{denied_application_body}");
        assert_eq!(
            denied_application_body["error"]["code"], "PACKAGE_REQUIRED",
            "{denied_application_body}"
        );

        let denied_proposal = serde_json::json!({
            "applicationId": "talent-application-1",
            "applicationVersion": 1,
            "recommendation": "hire",
            "scoreBps": 8750,
            "evidence": "Strong interview evidence"
        })
        .to_string();
        let mut ph = hdrs(
            &maker,
            "finance-fixture-a",
            "4",
            Some("recruit-live-enforced-proposal"),
        );
        json_headers(&mut ph);
        let (status, denied_proposal_body) = call(
            addr,
            "POST",
            "/api/v1/holdings/acme/talent/proposals",
            ph,
            Some(denied_proposal),
        )
        .await;
        assert_eq!(status, 403, "{denied_proposal_body}");
        assert_eq!(
            denied_proposal_body["error"]["code"], "PACKAGE_REQUIRED",
            "{denied_proposal_body}"
        );

        let (status, denied_workspace_body) = call(
            addr,
            "GET",
            "/api/v1/holdings/acme/talent/workspace",
            hdrs(&maker, "finance-fixture-a", "4", None),
            None,
        )
        .await;
        assert_eq!(status, 403, "{denied_workspace_body}");
        assert_eq!(
            denied_workspace_body["error"]["code"], "PACKAGE_REQUIRED",
            "{denied_workspace_body}"
        );

        let (status, denied_privacy_body) = call(
            addr,
            "GET",
            "/api/v1/holdings/acme/talent/candidates/talent-candidate-1/privacy",
            hdrs_company(&maker, "finance-fixture-a", "4", None),
            None,
        )
        .await;
        assert_eq!(status, 403, "{denied_privacy_body}");
        assert_eq!(
            denied_privacy_body["error"]["code"], "PACKAGE_REQUIRED",
            "{denied_privacy_body}"
        );

        let counts: (i64, i64, i64, i64) = sqlx::query_as(
            "SELECT (SELECT count(*)::bigint FROM talent_candidates WHERE email='enforced-denied@example.test'),\
             (SELECT count(*)::bigint FROM talent_applications WHERE id='talent-application-recruit-live-enforced-application'),\
             (SELECT count(*)::bigint FROM talent_proposals WHERE id='talent-proposal-recruit-live-enforced-proposal'),\
             (SELECT count(*)::bigint FROM command_receipts WHERE command_id IN ('recruit-live-enforced-candidate','recruit-live-enforced-application','recruit-live-enforced-proposal'))",
        )
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(counts, (0, 0, 0, 0));
    })
    .await;
}



