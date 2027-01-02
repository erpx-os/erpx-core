#![allow(dead_code)]
#[path = "../../support/finance/review-composition.rs"]
mod review;
use erpx_people_payroll_server::public::payroll_run_http::{
    PayrollCommandHttpBackend, PayrollCommandHttpTarget, people_payroll_command_router,
};
use erpx_people_payroll_server::public::payroll_summary_http::{
    PayrollReadHttpBackend, PayrollReadHttpTarget, people_payroll_router,
};
use erpx_platform_composition::field_service_reservation_read_http::FieldServiceReadScopeHeaders;
use erpx_platform_composition::people_payroll::{
    PeoplePayrollBackend, PeoplePayrollConfiguration, PeoplePayrollService,
};
use std::io::{Read, Write};
use std::net::TcpStream;
use std::sync::Arc;
use std::time::Duration;

fn hdrs(
    p: &review::Prepared,
    assignment_version: &str,
    key: Option<&str>,
) -> Vec<(String, String)> {
    hdrs_as(
        p.maker_token.expose(),
        "finance-fixture-a",
        assignment_version,
        key,
    )
}

fn hdrs_as(
    token: &str,
    assignment: &str,
    assignment_version: &str,
    key: Option<&str>,
) -> Vec<(String, String)> {
    let mut headers = vec![
        ("origin".to_owned(), "https://acme.example.test".to_owned()),
        (
            "cookie".to_owned(),
            format!("__Host-erpx-product={}", token),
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
    let service = Arc::new(PeoplePayrollService::new(
        p.authorizer.clone(),
        PeoplePayrollConfiguration::new(
            erpx_platform_shared_server::public::HoldingId::new("h001").unwrap(),
            erpx_platform_shared_server::public::CompanyId::new("company").unwrap(),
        ),
        p.system.scenario.clock.clone(),
    ));
    let backend = Arc::new(PeoplePayrollBackend::new(
        Arc::new(review::account::fixture::account::policy()),
        Arc::new(FieldServiceReadScopeHeaders),
        service,
    ));
    let command_backend: Arc<dyn PayrollCommandHttpBackend> = backend.clone();
    let read_backend: Arc<dyn PayrollReadHttpBackend> = backend;
    people_payroll_command_router(vec![PayrollCommandHttpTarget {
        host: "acme.example.test".into(),
        holding_slug: "acme".into(),
        origin: "https://acme.example.test".into(),
        backend: command_backend,
    }])
    .unwrap()
    .merge(
        people_payroll_router(vec![PayrollReadHttpTarget {
            host: "acme.example.test".into(),
            holding_slug: "acme".into(),
            origin: "https://acme.example.test".into(),
            backend: read_backend,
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
        "UPDATE assignments SET modules_json='[\"people_payroll\"]',version=$1 WHERE id='finance-fixture-a'",
    )
    .bind(version)
    .execute(pool)
    .await
    .unwrap();
    sqlx::raw_sql(
        "UPDATE assignments SET modules_json='[\"people_payroll\"]' WHERE id='finance-fixture-b'",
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
         VALUES('branch','branch','branch','Branch','company','company','branch','active') ON CONFLICT DO NOTHING;\
         INSERT INTO hr_people(id,user_id,company_id,legal_name,country_code,created_by,created_at,updated_at) \
         VALUES('person','user','company','Fixture person','TH','user',0,0);\
         INSERT INTO hr_pay_groups(id,company_id,name,country_code,currency,frequency,timezone,created_by,created_at,updated_at) \
         VALUES('group','company','Monthly','TH','THB','monthly','Asia/Bangkok','user',0,0);\
         INSERT INTO hr_engagements(id,person_id,company_id,worker_type,employment_type,status,start_date,job_title,currency,pay_group_id,created_by,created_at,updated_at) \
         VALUES('engagement','person','company','employee','salaried','active','2026-01-01','Engineer','THB','group','user',0,0);\
         INSERT INTO hr_compensation_revisions(id,engagement_id,effective_from,pay_frequency,base_amount_minor,hourly_rate_minor,currency,components_json,status,created_by,created_at,updated_at) \
         VALUES('compensation','engagement','2026-01-01','monthly',1000000,20000,'THB','[]','approved','user',0,0);\
         INSERT INTO hr_time_entries(id,engagement_id,company_id,work_date,regular_hours,overtime_hours,status,version,created_at,updated_at) \
         VALUES('time','engagement','company','2026-10-01',8,0,'approved',1,0,0);\
         INSERT INTO benefit_plans(id,company_id,name,provider,coverage_type,currency,employee_deduction_minor,employer_cost_minor,effective_from,effective_to,status,created_by,reviewed_by,version,created_at,updated_at) \
         VALUES('plan','company','Health Plus','Provider','employee','THB',1500,2000,'2026-01-01',NULL,'published','user','user',1,0,0);\
         INSERT INTO benefit_enrollment_windows(id,company_id,name,opens_on,closes_on,effective_on,status,created_by,reviewed_by,version,created_at,updated_at) \
         VALUES('window','company','Annual','2026-01-01','2026-01-31','2026-01-01','closed','user','user',1,0,0);\
         INSERT INTO benefit_elections(id,company_id,person_id,engagement_id,plan_id,plan_version,window_id,window_version,coverage_type,dependent_ids_json,currency,employee_deduction_minor,employer_cost_minor,effective_from,effective_to,status,created_by,submitted_by,provider_reference,acknowledged_by,released_by,version,created_at,updated_at) \
         VALUES('election','company','person','engagement','plan',1,'window',1,'employee','[]','THB',1500,2000,'2026-01-01',NULL,'released','user','user','ref','user','user',1,0,0);\
         INSERT INTO benefit_payroll_inputs(id,election_id,company_id,person_id,engagement_id,currency,employee_deduction_minor,employer_cost_minor,effective_from,effective_to,source_election_version,status,released_by,created_at) \
         VALUES('benefit-input-1','election','company','person','engagement','THB',1500,2000,'2026-01-01',NULL,1,'released','user',0)",
    )
    .execute(p.system.holdings[0].raw())
    .await
    .unwrap();
}

#[tokio::test]
async fn people_live_payroll_round_trip_and_denied_role() {
    review::account::with_system(|system| async move {
        let p = review::setup_with_finance(system, false).await;
        grant(
            &p,
            2,
            &[
                "payroll.prepare",
                "payroll.read",
                "payroll.approve",
                "finance.read",
                "finance.approve",
                "module.people_payroll.read",
            ],
            4,
        )
        .await;
        seed(&p).await;
        let addr = serve(router(&p)).await;
        let pool = p.system.holdings[0].raw();
        let create_body = r#"{"payGroupId":"group","periodStart":"2026-10-01","periodEnd":"2026-10-02","payDate":"2026-10-02","currency":"THB","mode":"preview"}"#
            .to_owned();

        let mut ch = hdrs(&p, "4", Some("people-live-run-create-1"));
        ch.push((
            "content-type".to_owned(),
            "application/json".to_owned(),
        ));
        let (status, created) = call(
            addr,
            "POST",
            "/api/v1/holdings/acme/people/payroll/runs",
            ch,
            Some(create_body.clone()),
        )
        .await;
        assert_eq!(status, 200, "{created}");
        let id = created["data"]["id"].as_str().expect("run id").to_owned();
        assert_eq!(id, "payrun-people-live-run-create-1", "{created}");

        let mut rh = hdrs(&p, "4", Some("people-live-run-create-1"));
        rh.push((
            "content-type".to_owned(),
            "application/json".to_owned(),
        ));
        let (status, replayed) = call(
            addr,
            "POST",
            "/api/v1/holdings/acme/people/payroll/runs",
            rh,
            Some(create_body.clone()),
        )
        .await;
        assert_eq!(status, 200, "{replayed}");
        assert_eq!(replayed["data"]["id"], id, "{replayed}");

        let mut fh = hdrs_as(
            p.reviewer_token.expose(),
            "finance-fixture-b",
            "3",
            Some("people-live-run-create-1"),
        );
        fh.push((
            "content-type".to_owned(),
            "application/json".to_owned(),
        ));
        let (status, foreign) = call(
            addr,
            "POST",
            "/api/v1/holdings/acme/people/payroll/runs",
            fh,
            Some(create_body.clone()),
        )
        .await;
        assert_eq!(status, 409, "{foreign}");
        assert_eq!(foreign["error"]["code"], "IDEMPOTENCY_CONFLICT", "{foreign}");
        assert!(foreign.get("data").is_none(), "{foreign}");

        let foreign_counts: (i64, i64) = sqlx::query_as(
            "SELECT (SELECT count(*)::bigint FROM hr_payroll_runs WHERE company_id='company'),\
             (SELECT count(*)::bigint FROM command_receipts WHERE command_id='people-live-run-create-1') \
             FROM hr_payroll_runs WHERE id=$1",
        )
        .bind(&id)
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(foreign_counts, (1, 1));

        let mut kh = hdrs(&p, "4", Some("people-live-run-calc-1"));
        kh.push((
            "content-type".to_owned(),
            "application/json".to_owned(),
        ));
        let (status, calculated) = call(
            addr,
            "POST",
            &format!("/api/v1/holdings/acme/people/payroll/runs/{id}/calculate"),
            kh,
            Some("{}".to_owned()),
        )
        .await;
        assert_eq!(status, 200, "{calculated}");
        assert_eq!(calculated["data"]["status"], "preview", "{calculated}");
        assert_eq!(calculated["data"]["totals"]["gross"], 1_000_000, "{calculated}");
        assert_eq!(
            calculated["data"]["totals"]["deductions"], 1_500,
            "{calculated}"
        );
        assert_eq!(calculated["data"]["totals"]["net"], 998_500, "{calculated}");

        let (status, detail) = call(
            addr,
            "GET",
            &format!("/api/v1/holdings/acme/people/payroll/runs/{id}"),
            hdrs(&p, "4", None),
            None,
        )
        .await;
        assert_eq!(status, 200, "{detail}");
        assert_eq!(detail["data"]["run"]["id"], id, "{detail}");
        assert_eq!(detail["data"]["run"]["pay_group_id"], "group", "{detail}");
        assert_eq!(detail["data"]["run"]["status"], "preview", "{detail}");

        let (status, listed) = call(
            addr,
            "GET",
            "/api/v1/holdings/acme/people/payroll/runs",
            hdrs(&p, "4", None),
            None,
        )
        .await;
        assert_eq!(status, 200, "{listed}");
        let rows = listed["data"].as_array().expect("run rows");
        assert_eq!(rows.len(), 1, "{listed}");
        assert_eq!(rows[0]["id"], id, "{listed}");
        assert_eq!(rows[0]["status"], "preview", "{listed}");

        let stored: (String, i64, i64, i64) = sqlx::query_as(
            "SELECT status,version::bigint,\
             (SELECT count(*)::bigint FROM hr_payroll_items WHERE run_id=$1),\
             (SELECT count(*)::bigint FROM command_receipts WHERE command_id IN ('people-live-run-create-1','people-live-run-calc-1')) \
             FROM hr_payroll_runs WHERE id=$1 AND company_id='company'",
        )
        .bind(&id)
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(stored, ("preview".to_owned(), 2, 1, 2));

        grant(
            &p,
            3,
            &["payroll.read", "module.people_payroll.read"],
            5,
        )
        .await;

        let mut dh = hdrs(&p, "5", Some("people-live-denied-create-1"));
        dh.push((
            "content-type".to_owned(),
            "application/json".to_owned(),
        ));
        let (status, denied) = call(
            addr,
            "POST",
            "/api/v1/holdings/acme/people/payroll/runs",
            dh,
            Some(create_body.clone()),
        )
        .await;
        assert_eq!(status, 403, "{denied}");

        let mut dkh = hdrs(&p, "5", Some("people-live-denied-calc-1"));
        dkh.push((
            "content-type".to_owned(),
            "application/json".to_owned(),
        ));
        let (status, denied_calc) = call(
            addr,
            "POST",
            &format!("/api/v1/holdings/acme/people/payroll/runs/{id}/calculate"),
            dkh,
            Some("{}".to_owned()),
        )
        .await;
        assert_eq!(status, 403, "{denied_calc}");

        let after: (i64, String, i64, i64) = sqlx::query_as(
            "SELECT (SELECT count(*)::bigint FROM hr_payroll_runs WHERE company_id='company'),\
             status,version::bigint,\
             (SELECT count(*)::bigint FROM hr_payroll_items WHERE run_id=$1) \
             FROM hr_payroll_runs WHERE id=$1",
        )
        .bind(&id)
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(after, (1, "preview".to_owned(), 2, 1));

        let (status, listed) = call(
            addr,
            "GET",
            "/api/v1/holdings/acme/people/payroll/runs",
            hdrs(&p, "5", None),
            None,
        )
        .await;
        assert_eq!(status, 200, "{listed}");
        assert_eq!(listed["data"].as_array().unwrap().len(), 1, "{listed}");
    })
    .await;
}

fn relationships_router(p: &review::Prepared) -> axum::Router {
    let service = Arc::new(
        erpx_platform_composition::identity_access::IdentityAccessService::new(
            p.authorizer.clone(),
            erpx_platform_composition::identity_access::IdentityAccessConfiguration::new(
                erpx_platform_shared_server::public::HoldingId::new("h001").unwrap(),
                erpx_platform_shared_server::public::CompanyId::new("company").unwrap(),
            ),
            p.system.scenario.clock.clone(),
            p.system.control.clone(),
        ),
    );
    let backend = Arc::new(
        erpx_platform_composition::identity_access::IdentityAccessBackend::new(
            Arc::new(review::account::fixture::account::policy()),
            Arc::new(FieldServiceReadScopeHeaders),
            service,
        ),
    );
    let backend: Arc<
        dyn erpx_identity_access_server::public::people_access_http::PeopleRelationshipsHttpBackend,
    > = backend;
    erpx_identity_access_server::public::people_access_http::people_relationships_http_router(
        vec![
            erpx_identity_access_server::public::people_access_http::PeopleRelationshipsHttpTarget {
                host: "acme.example.test".into(),
                holding_slug: "acme".into(),
                origin: "https://acme.example.test".into(),
                backend,
            },
        ],
    )
    .unwrap()
}

#[tokio::test]
async fn people_relationships_snapshot_stamped_read_and_fail_closed_denies() {
    review::account::with_system(|system| async move {
        let p = review::setup_with_finance(system, false).await;
        grant(
            &p,
            2,
            &["people.relationships.manage", "module.people_payroll.read"],
            4,
        )
        .await;
        seed(&p).await;
        let addr = serve(relationships_router(&p)).await;
        let path = "/api/v1/holdings/acme/iam/people-relationships";

        let (status, snapshot) = call(addr, "GET", path, hdrs(&p, "4", None), None).await;
        assert_eq!(status, 200, "{snapshot}");
        assert_eq!(snapshot["context"]["companyId"], "company", "{snapshot}");
        assert!(snapshot.get("data").is_some(), "{snapshot}");

        let mut unstamped: Vec<(String, String)> = hdrs(&p, "4", None)
            .into_iter()
            .filter(|(name, _)| name != "x-erpx-context-revision")
            .collect();
        let (status, unstamped) = call(addr, "GET", path, unstamped, None).await;
        assert_eq!(status, 409, "{unstamped}");
        assert_eq!(unstamped["error"]["code"], "WORK_CONTEXT_CHANGED", "{unstamped}");
        assert!(unstamped.get("data").is_none(), "{unstamped}");

        let signed_out = vec![(
            "origin".to_owned(),
            "https://acme.example.test".to_owned(),
        )];
        let (status, signed_out) = call(addr, "GET", path, signed_out, None).await;
        assert_ne!(status, 200, "{signed_out}");
        assert!(signed_out.get("data").is_none(), "{signed_out}");
        assert!(signed_out["error"]["code"].is_string(), "{signed_out}");

        grant(&p, 3, &["module.people_payroll.read"], 5).await;
        let (status, denied) = call(addr, "GET", path, hdrs(&p, "5", None), None).await;
        assert_eq!(status, 403, "{denied}");
        assert!(denied.get("data").is_none(), "{denied}");
    })
    .await;
}

fn management_router(p: &review::Prepared) -> axum::Router {
    let service = Arc::new(
        erpx_platform_composition::identity_access::IdentityAccessService::new(
            p.authorizer.clone(),
            erpx_platform_composition::identity_access::IdentityAccessConfiguration::new(
                erpx_platform_shared_server::public::HoldingId::new("h001").unwrap(),
                erpx_platform_shared_server::public::CompanyId::new("company").unwrap(),
            ),
            p.system.scenario.clock.clone(),
            p.system.control.clone(),
        ),
    );
    let backend = Arc::new(
        erpx_platform_composition::identity_access::IdentityAccessBackend::new(
            Arc::new(review::account::fixture::account::policy()),
            Arc::new(FieldServiceReadScopeHeaders),
            service,
        ),
    );
    let backend: Arc<
        dyn erpx_identity_access_server::public::user_management::UserManagementHttpBackend,
    > = backend;
    erpx_identity_access_server::public::user_management::user_management_http_router(vec![
        erpx_identity_access_server::public::user_management::UserManagementHttpTarget {
            host: "acme.example.test".into(),
            holding_slug: "acme".into(),
            origin: "https://acme.example.test".into(),
            backend,
        },
    ])
    .unwrap()
}

async fn seed_review(p: &review::Prepared) {
    sqlx::raw_sql(
        "UPDATE assignments SET valid_from=0,valid_until=9999999999999 WHERE id='finance-fixture-a';INSERT INTO hr_people(id,user_id,company_id,legal_name,country_code,status,version,created_by,created_at,updated_at) VALUES('person-target','target-user','company','Target Person','TH','active',1,'fixture',0,0);INSERT INTO iam_roles(company_id,id,name,built_in,published_revision,status) VALUES('*','custom_grant','Synthetic Grant authority',false,1,'active');INSERT INTO iam_role_revisions(company_id,role_id,revision,permissions_json,grantable_json,scopes_json,created_by,created_at) VALUES('*','custom_grant',1,'[]','[]','[\"holding\"]','fixture',0);INSERT INTO iam_members(company_id,user_id,principal_id,person_id,status,login_policy,version) VALUES('company','target-user','local:target-user','person-target','active','local',1);INSERT INTO um_policies(company_id,id,version,definition) VALUES('company','policy-review',1,'{\"archived\":false,\"name\":\"Review policy\",\"grants\":[{\"roleId\":\"custom_grant\",\"expectedRoleRevision\":1,\"scopeKind\":\"holding\",\"scopeNodeId\":null,\"validUntil\":1900000000000}]}');INSERT INTO um_attachments(company_id,id,version,definition,author_id,parent_id) VALUES('company','attachment-review',1,'{\"archived\":false,\"policyId\":\"policy-review\",\"target\":\"person\",\"targetId\":\"company\",\"exclusions\":[]}','fixture-a','finance-fixture-a');INSERT INTO um_candidates(id,company_id,person_id,user_id,attachment_id,attachment_version,policy_version,grant_index,definition,status,created_at) VALUES('candidate-review','company','person-target','target-user','attachment-review',1,1,0,'{\"userId\":\"target-user\",\"roleId\":\"custom_grant\",\"expectedRoleRevision\":1,\"scopeKind\":\"holding\",\"scopeNodeId\":null,\"validUntil\":1900000000000,\"reason\":\"Policy: Review policy\"}','pending',1800000000000);",
    )
    .execute(p.system.holdings[0].raw())
    .await
    .unwrap();
}

#[tokio::test]
async fn identity_apply_review_http_denies_people_manage_without_iam_review_and_fences_replay() {
    review::account::with_system(|system| async move {
        let p = review::setup_with_finance(system, false).await;
        grant(&p, 2, &["people.manage", "module.identity_access.read"], 4).await;
        seed_review(&p).await;
        let addr = serve(management_router(&p)).await;
        let pool = p.system.holdings[0].raw();
        let path = "/api/v1/holdings/acme/iam/user-management/reviews/apply";
        let body =
            "{\"candidateId\":\"candidate-review\",\"parentId\":\"finance-fixture-a\"}".to_owned();
        let mut denied_headers = hdrs(&p, "4", Some("identity-review-apply-1"));
        denied_headers.push(("content-type".to_owned(), "application/json".to_owned()));
        let (status, denied) = call(
            addr,
            "POST",
            path,
            denied_headers,
            Some(body.clone()),
        )
        .await;
        assert_eq!(status, 403, "{denied}");
        assert_eq!(denied["error"]["code"], "PERMISSION_REQUIRED", "{denied}");
        assert!(denied.get("data").is_none(), "{denied}");
        let mut denied_replay_headers = hdrs(&p, "4", Some("identity-review-apply-1"));
        denied_replay_headers.push(("content-type".to_owned(), "application/json".to_owned()));
        let (status, denied_replay) = call(
            addr,
            "POST",
            path,
            denied_replay_headers,
            Some(body.clone()),
        )
        .await;
        assert_eq!(status, 403, "{denied_replay}");
        assert_eq!(
            denied_replay["error"]["code"], "PERMISSION_REQUIRED",
            "{denied_replay}"
        );
        assert!(denied_replay.get("data").is_none(), "{denied_replay}");
        let after_denials: String =
            sqlx::query_scalar("SELECT status FROM um_candidates WHERE id='candidate-review'")
                .fetch_one(pool)
                .await
                .unwrap();
        assert_eq!(after_denials, "pending");
        let denied_assignments: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM assignments WHERE company_id='company' AND source='policy' AND source_id='candidate-review' AND user_id='target-user' AND role='custom_grant'",
        )
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(denied_assignments, 0);
        grant(
            &p,
            3,
            &["people.manage", "iam.review", "module.identity_access.read"],
            5,
        )
        .await;
        let mut allowed_headers = hdrs(&p, "5", Some("identity-review-apply-1"));
        allowed_headers.push(("content-type".to_owned(), "application/json".to_owned()));
        let (status, applied) = call(
            addr,
            "POST",
            path,
            allowed_headers,
            Some(body.clone()),
        )
        .await;
        assert_eq!(status, 200, "{applied}");
        assert_eq!(applied["data"]["id"], "candidate-review", "{applied}");
        let assignment_id = applied["data"]["assignmentId"]
            .as_str()
            .unwrap()
            .to_owned();
        assert!(!assignment_id.is_empty(), "{applied}");
        let mut replay_headers = hdrs(&p, "5", Some("identity-review-apply-1"));
        replay_headers.push(("content-type".to_owned(), "application/json".to_owned()));
        let (status, replayed) = call(
            addr,
            "POST",
            path,
            replay_headers,
            Some(body.clone()),
        )
        .await;
        assert_eq!(status, 409, "{replayed}");
        assert_eq!(replayed["error"]["code"], "REVIEW_CHANGED", "{replayed}");
        assert!(replayed.get("data").is_none(), "{replayed}");
        let active_assignments: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM assignments WHERE company_id='company' AND source='policy' AND source_id='candidate-review' AND user_id='target-user' AND role='custom_grant'",
        )
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(active_assignments, 1);
        let stored: Option<String> =
            sqlx::query_scalar("SELECT assignment_id FROM um_candidates WHERE id='candidate-review'")
                .fetch_one(pool)
                .await
                .unwrap();
        assert_eq!(stored.as_deref(), Some(assignment_id.as_str()));
        grant(&p, 4, &["people.manage", "module.identity_access.read"], 6).await;
        let mut revoked_headers = hdrs(&p, "6", Some("identity-review-apply-1"));
        revoked_headers.push(("content-type".to_owned(), "application/json".to_owned()));
        let (status, revoked_replay) = call(
            addr,
            "POST",
            path,
            revoked_headers,
            Some(body.clone()),
        )
        .await;
        assert_eq!(status, 403, "{revoked_replay}");
        assert_eq!(
            revoked_replay["error"]["code"], "PERMISSION_REQUIRED",
            "{revoked_replay}"
        );
        assert!(revoked_replay.get("data").is_none(), "{revoked_replay}");
        let final_assignments: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM assignments WHERE company_id='company' AND source='policy' AND source_id='candidate-review' AND user_id='target-user' AND role='custom_grant'",
        )
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(final_assignments, 1);
        let final_status: String =
            sqlx::query_scalar("SELECT status FROM um_candidates WHERE id='candidate-review'")
                .fetch_one(pool)
                .await
                .unwrap();
        assert_eq!(final_status, "active");
    })
    .await;
}
