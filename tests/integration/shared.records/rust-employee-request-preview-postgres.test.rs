//! Native employee-request preview on a disposable Holding database with real
//! Account/IAM authority and owner facts. Nothing is saved or routed.
#![allow(dead_code)]
#[path = "../../support/finance/review-composition.rs"]
mod review;

use erpx_identity_access_server::public::work_context::HoldingWorkspaceRequest;
use erpx_platform_composition::records::RecordsConfiguration;
use erpx_platform_composition::records::records_preview::RecordsPreviewService;
use erpx_platform_runtime_server::public::postgres::PgTransactionError;
use erpx_platform_shared_server::public::{
    BusinessError, Clock, CompanyId, FailureKind, HoldingId,
};
use erpx_records_server::public::employee_request_save::{SaveEmployeeRequestInput, SaveItem};
use std::sync::Arc;

#[derive(Clone)]
struct TestClock(Arc<review::account::fixture::MutableClock>);

impl Clock for TestClock {
    fn now(&self) -> erpx_platform_shared_server::public::TimestampMillis {
        self.0.now()
    }
}

fn business(error: PgTransactionError<BusinessError>) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        other => panic!("expected an owner business failure, got {other:?}"),
    }
}

async fn setup(
    system: review::account::System,
) -> (review::Prepared, RecordsPreviewService<TestClock>) {
    let p = review::setup_without_finance_references(system).await;
    let pool = &p.system.holdings[0];
    sqlx::raw_sql(
        "INSERT INTO iam_roles(company_id,id,name,built_in,published_revision,status) \
         VALUES('*','custom_records_writer','Synthetic Records writer',false,2,'active'),\
               ('*','custom_preparer','Synthetic preparer',false,1,'active'),\
               ('*','custom_reviewer','Synthetic reviewer',false,1,'active'),\
               ('*','custom_payer','Synthetic payer',false,1,'active') ON CONFLICT DO NOTHING;\
         INSERT INTO iam_role_revisions(company_id,role_id,revision,permissions_json,grantable_json,scopes_json,created_by,created_at) \
         VALUES('*','custom_records_writer',1,'[\"records.read\"]','[]','[\"holding\",\"branch\",\"department\"]','synthetic-fixture',0),\
               ('*','custom_records_writer',2,'[\"records.read\",\"workflow.people_manager\",\"company.owner\"]','[]','[\"holding\",\"branch\",\"department\"]','synthetic-fixture',0),\
               ('*','custom_preparer',1,'[\"records.read\",\"workflow.finance_preparer\"]','[]','[\"holding\",\"branch\",\"department\"]','synthetic-fixture',0),\
               ('*','custom_reviewer',1,'[\"records.read\",\"workflow.finance_approver\"]','[]','[\"holding\",\"branch\",\"department\"]','synthetic-fixture',0),\
               ('*','custom_payer',1,'[\"records.read\",\"workflow.treasury\"]','[]','[\"holding\",\"branch\",\"department\"]','synthetic-fixture',0) ON CONFLICT DO NOTHING;\
         UPDATE iam_roles SET published_revision=2 WHERE id='custom_records_writer';\
         UPDATE assignments SET role='custom_records_writer',modules_json='[\"support\"]',valid_from=0,valid_until=4102444800000,revoked_at=NULL WHERE user_id IN ('fixture-a','fixture-b') AND company_id='company';\
         INSERT INTO organization_nodes(id,kind,slug,display_name,parent_id,company_id,branch_id,status) \
         VALUES('branch','branch','branch','Branch','company','company','branch','active'),\
               ('dept','department','dept','Department','branch','company','branch','active') ON CONFLICT DO NOTHING;\
         INSERT INTO staff_levels(id,company_id,code,name,rank,active,version,created_at,updated_at,level_number) \
         VALUES('level-1','company','L1','Executive',1,1,1,0,0,1),\
               ('level-2','company','L2','Manager',2,1,1,0,0,2),\
               ('level-3','company','L3','Staff',3,1,1,0,0,3) ON CONFLICT DO NOTHING;\
         INSERT INTO organization_positions(id,company_id,branch_id,department_id,title,level_id,is_ceo,active,version,created_by,created_at,updated_at) \
         VALUES('pos-req','company','branch','dept','Requester','level-3',0,1,1,'fixture-a',0,0),\
               ('pos-head','company','branch','dept','Head','level-2',0,1,1,'fixture-a',0,0),\
               ('pos-ceo','company',NULL,NULL,'CEO','level-1',1,1,1,'fixture-a',0,0),\
               ('pos-pay','company','branch','dept','Treasury','level-2',0,1,1,'fixture-a',0,0) ON CONFLICT DO NOTHING;\
         INSERT INTO hr_people(id,user_id,company_id,legal_name,country_code,status,version,created_by,created_at,updated_at) \
         VALUES('person-a','fixture-a','company','Fixture A','TH','active',1,'fixture-a',0,0),\
               ('person-b','fixture-b','company','Fixture B','TH','active',1,'fixture-a',0,0),\
               ('person-head','head-user','company','Head Person','TH','active',1,'fixture-a',0,0),\
               ('person-rev','reviewer-user','company','Reviewer Person','TH','active',1,'fixture-a',0,0),\
               ('person-pay','payer-user','company','Payer Person','TH','active',1,'fixture-a',0,0) ON CONFLICT DO NOTHING;\
         DELETE FROM hr_engagements WHERE id IN ('engagement-a','engagement-b','engagement-head','engagement-rev','engagement-pay');\
         INSERT INTO hr_engagements(id,person_id,company_id,branch_id,department_id,worker_type,employment_type,status,start_date,job_title,currency,version,created_by,created_at,updated_at,level_id,manager_person_id,position_id) \
         VALUES('engagement-a','person-a','company','branch','dept','employee','salaried','active','2020-01-01','Staff','THB',1,'fixture-a',0,0,'level-3','person-head','pos-req'),\
               ('engagement-b','person-b','company','branch','dept','employee','salaried','active','2020-01-01','Preparer','THB',1,'fixture-a',0,0,'level-3','person-pay','pos-req'),\
               ('engagement-head','person-head','company','branch','dept','employee','salaried','active','2020-01-01','Head','THB',1,'fixture-a',0,0,'level-2','person-rev','pos-head'),\
               ('engagement-rev','person-rev','company',NULL,NULL,'employee','salaried','active','2020-01-01','CEO','THB',1,'fixture-a',0,0,'level-1',NULL,'pos-ceo'),\
               ('engagement-pay','person-pay','company','branch','dept','employee','salaried','active','2020-01-01','Treasury','THB',1,'fixture-a',0,0,'level-2','person-rev','pos-pay');\
         INSERT INTO assignments(id,user_id,role,modules_json,company_id,valid_from,valid_until,revoked_at,version,scope_kind) \
         VALUES('assignment-head','head-user','custom_records_writer','[\"support\"]','company',0,4102444800000,NULL,1,'holding'),\
               ('assignment-rev','reviewer-user','custom_reviewer','[\"support\"]','company',0,4102444800000,NULL,1,'holding'),\
               ('assignment-pay','payer-user','custom_payer','[\"support\"]','company',0,4102444800000,NULL,1,'holding') ON CONFLICT DO NOTHING;\
         UPDATE assignments SET role='custom_preparer',valid_from=0,valid_until=4102444800000 WHERE user_id='fixture-b' AND company_id='company';\
         INSERT INTO authority_seats(company_id,kind,scope_id,version,person_id,effective_at) \
         VALUES('company','head','dept',1,'person-head',0) ON CONFLICT(company_id,kind,scope_id) DO UPDATE SET person_id=excluded.person_id,effective_at=excluded.effective_at;\
         INSERT INTO service_teams(id,company_id,name,active,version,configuration_json,created_by,created_at,updated_at) \
         VALUES('preview-team','company','IT service desk',1,1,'{}','fixture-a',0,0) ON CONFLICT DO NOTHING;\
         INSERT INTO service_team_members(company_id,team_id,user_id,responsibility) \
         VALUES('company','preview-team','fixture-a','lead') ON CONFLICT DO NOTHING;\
         INSERT INTO service_team_coverage(company_id,team_id,category,scope_kind,scope_node_id) \
         VALUES('company','preview-team','it','holding','company') ON CONFLICT DO NOTHING;"
    )
    .execute(pool.raw())
    .await
    .unwrap();
    for sql in [
        "INSERT INTO employee_requests(id,company_id,kind,category,title,description,location,impact,items_json,currency,state,branch_id,department_id,requester_user_id,created_by,version,evidence_version,created_at,updated_at) VALUES('preview-draft','company','service','it','Draft','Not submitted','Office','normal','[]','','draft','branch','dept','fixture-a','fixture-a',1,1,0,0) ON CONFLICT DO NOTHING",
        "INSERT INTO employee_requests(id,company_id,kind,category,title,description,location,impact,items_json,currency,state,branch_id,department_id,requester_user_id,created_by,version,evidence_version,created_at,updated_at) VALUES('preview-submitted','company','purchase','purchasing','Submitted','Already routed','Office','normal','[]','','queued','branch','dept','fixture-a','fixture-a',1,1,0,0) ON CONFLICT DO NOTHING",
    ] {
        sqlx::query(sqlx::AssertSqlSafe(sql))
            .execute(pool.raw())
            .await
            .unwrap();
    }
    let clock = Arc::new(TestClock(p.system.scenario.clock.clone()));
    let service = RecordsPreviewService::new(
        p.authorizer.clone(),
        RecordsConfiguration::new(
            HoldingId::new("h001").unwrap(),
            CompanyId::new("company").unwrap(),
        ),
        clock,
    );
    (p, service)
}

fn input(kind: &str, category: &str, needed_date: &str, item: bool) -> SaveEmployeeRequestInput {
    SaveEmployeeRequestInput {
        kind: kind.into(),
        category: category.into(),
        title: "Laptop".into(),
        description: "Replace the damaged workstation".into(),
        location: "Office".into(),
        impact: "normal".into(),
        branch_id: Some("branch".into()),
        department_id: Some("dept".into()),
        needed_date: needed_date.into(),
        currency: "THB".into(),
        items: item
            .then(|| {
                vec![SaveItem {
                    description: "Laptop".into(),
                    quantity: "1".into(),
                    unit: "each".into(),
                    estimated_cost: String::new(),
                }]
            })
            .unwrap_or_default(),
        parent_request_id: None,
        expected_version: 1,
    }
}

async fn run(
    service: &RecordsPreviewService<TestClock>,
    p: &review::Prepared,
    request: SaveEmployeeRequestInput,
    id: Option<String>,
) -> Result<serde_json::Value, PgTransactionError<BusinessError>> {
    service
        .preview(
            "acme.example.test",
            p.maker.clone(),
            {
                let selection = p.maker_selection.clone();
                move || Ok(selection)
            },
            id,
            request,
        )
        .await
        .map(|response| response.data)
}

#[tokio::test]
async fn previews_service_equipment_and_purchase_routes_without_writing() {
    review::account::with_system(|system| async move {
        let (p, service) = setup(system).await;
        let pool = &p.system.holdings[0];
        let before: i64 =
            sqlx::query_scalar("SELECT count(*) FROM employee_requests WHERE company_id='company'")
                .fetch_one(pool.raw())
                .await
                .unwrap();

        let service_preview = run(&service, &p, input("service", "it", "", false), None)
            .await
            .unwrap();
        assert_eq!(service_preview["team"], "IT service desk");
        assert_eq!(service_preview["steps"][0]["label"], "Receive and assign");
        assert_eq!(service_preview["steps"][0]["person"], "IT service desk");
        assert_eq!(service_preview["steps"][2]["person"], "Requester");
        assert_eq!(service_preview["blockers"], serde_json::json!([]));

        let uncovered = run(
            &service,
            &p,
            input("service", "housekeeping", "", false),
            None,
        )
        .await
        .unwrap();
        assert_eq!(uncovered["steps"], serde_json::json!([]));
        assert_eq!(
            uncovered["setupPath"],
            "/settings?section=approvals&tab=templates#service-teams"
        );
        assert!(
            uncovered["blockers"][0]
                .as_str()
                .unwrap()
                .contains("coverage")
        );

        let equipment = run(
            &service,
            &p,
            input("equipment", "it", "2026-12-01", true),
            None,
        )
        .await
        .unwrap();
        assert_eq!(equipment["blockers"], serde_json::json!([]));
        assert_eq!(equipment["steps"].as_array().unwrap().len(), 1);
        assert_eq!(equipment["steps"][0]["label"], "department approval");
        assert_eq!(equipment["steps"][0]["person"], "Head Person");
        assert_eq!(equipment["setupPath"], format!("/profiles/fixture-a"));

        let purchase = run(
            &service,
            &p,
            input("purchase", "purchasing", "", true),
            None,
        )
        .await
        .unwrap();
        assert_eq!(purchase["blockers"], serde_json::json!([]));
        let steps = purchase["steps"].as_array().unwrap();
        assert_eq!(steps.len(), 3);
        assert_eq!(steps[0]["label"], "department approval");
        assert_eq!(steps[0]["person"], "Head Person");
        assert_eq!(steps[1]["label"], "accounts review");
        assert_eq!(steps[1]["person"], "Fixture B");
        assert_eq!(steps[2]["label"], "accounts approval");
        assert_eq!(steps[2]["person"], "Reviewer Person");

        let after: i64 =
            sqlx::query_scalar("SELECT count(*) FROM employee_requests WHERE company_id='company'")
                .fetch_one(pool.raw())
                .await
                .unwrap();
        assert_eq!(after, before);
    })
    .await;
}

#[tokio::test]
async fn denies_outsiders_non_members_and_locked_drafts() {
    review::account::with_system(|system| async move {
        let (p, service) = setup(system).await;
        let foreign = service
            .preview(
                "acme.example.test",
                p.maker.clone(),
                {
                    let selection = HoldingWorkspaceRequest {
                        company_id: CompanyId::new("foreign").unwrap(),
                        ..p.maker_selection.clone()
                    };
                    move || Ok(selection)
                },
                None,
                input("purchase", "purchasing", "", true),
            )
            .await
            .unwrap_err();
        let foreign = business(foreign);
        assert_eq!(foreign.code, "RECORDS_SCOPE_REQUIRED");
        assert_eq!(foreign.kind, FailureKind::Forbidden);

        let outsider = service
            .preview(
                "acme.example.test",
                p.reviewer.clone(),
                {
                    let selection = p.reviewer_selection.clone();
                    move || Ok(selection)
                },
                Some("preview-draft".to_owned()),
                input("service", "it", "", false),
            )
            .await
            .unwrap_err();
        let outsider = business(outsider);
        assert_eq!(outsider.code, "REQUEST_NOT_FOUND");
        assert_eq!(outsider.kind, FailureKind::NotFound);

        let locked = run(
            &service,
            &p,
            input("purchase", "purchasing", "", true),
            Some("preview-submitted".to_owned()),
        )
        .await
        .unwrap_err();
        let locked = business(locked);
        assert_eq!(locked.code, "REQUEST_LOCKED");
        assert_eq!(locked.kind, FailureKind::Forbidden);

        let pool = &p.system.holdings[0];
        sqlx::query("UPDATE assignments SET revoked_at=1 WHERE user_id='fixture-b' AND company_id='company'")
            .execute(pool.raw())
            .await
            .unwrap();
        let non_member = service
            .preview(
                "acme.example.test",
                p.reviewer.clone(),
                {
                    let selection = p.reviewer_selection.clone();
                    move || Ok(selection)
                },
                None,
                input("purchase", "purchasing", "", true),
            )
            .await;
        assert!(non_member.is_err());
    })
    .await;
}

mod preview_http {
    use super::*;
    use axum::body::{Body, to_bytes};
    use axum::http::{HeaderMap, Request, StatusCode, header};
    use erpx_platform_composition::{
        records_command::ActEmployeeRequestInput,
        records_request_ai::QueueRequestAiInput,
        records_requests_http::{
            RecordsRequestsBackend, RecordsRequestsFuture, RecordsRequestsTarget,
            records_requests_router,
        },
    };
    use serde_json::{Value, json};
    use tower::ServiceExt;

    struct RouteBackend(Value);

    impl RecordsRequestsBackend for RouteBackend {
        fn save<'a>(
            &'a self,
            _: &'a str,
            _: &'a HeaderMap,
            _: Option<String>,
            _: SaveEmployeeRequestInput,
        ) -> RecordsRequestsFuture<'a> {
            unreachable!("preview must use its exact route")
        }

        fn detail<'a>(
            &'a self,
            _: &'a str,
            _: &'a HeaderMap,
            _: String,
        ) -> RecordsRequestsFuture<'a> {
            unreachable!("preview must use its exact route")
        }

        fn list<'a>(&'a self, _: &'a str, _: &'a HeaderMap) -> RecordsRequestsFuture<'a> {
            unreachable!("preview must use its exact route")
        }

        fn act<'a>(
            &'a self,
            _: &'a str,
            _: &'a HeaderMap,
            _: String,
            _: ActEmployeeRequestInput,
        ) -> RecordsRequestsFuture<'a> {
            unreachable!("preview must use its exact route")
        }

        fn preview<'a>(
            &'a self,
            _: &'a str,
            headers: &'a HeaderMap,
            request_id: Option<String>,
            input: SaveEmployeeRequestInput,
        ) -> RecordsRequestsFuture<'a> {
            Box::pin(async move {
                if !headers.contains_key(header::COOKIE) {
                    return Err(BusinessError::new(
                        FailureKind::Unauthenticated,
                        "UNAUTHENTICATED",
                        "Sign in to continue.",
                    ));
                }
                assert_eq!(request_id.as_deref(), Some("draft-1"));
                assert_eq!(input.kind, "service");
                Ok((self.0.clone(), json!({"userId": "fixture-a"})))
            })
        }

        fn ai_status<'a>(
            &'a self,
            _: &'a str,
            _: &'a HeaderMap,
            _: String,
        ) -> RecordsRequestsFuture<'a> {
            unreachable!("preview must use its exact route")
        }

        fn ai_queue<'a>(
            &'a self,
            _: &'a str,
            _: &'a HeaderMap,
            _: String,
            _: QueueRequestAiInput,
            _: String,
        ) -> RecordsRequestsFuture<'a> {
            unreachable!("preview must use its exact route")
        }
    }

    async fn send(data: Value, headers: &[(&str, &str)]) -> (StatusCode, HeaderMap, Value) {
        let router = records_requests_router(vec![RecordsRequestsTarget {
            host: "acme.example.test".into(),
            holding_slug: "acme".into(),
            origin: "https://acme.example.test".into(),
            backend: Arc::new(RouteBackend(data)),
        }])
        .unwrap();
        let mut request = Request::post("/api/v1/holdings/acme/requests/preview")
            .header(header::HOST, "acme.example.test")
            .header(header::CONTENT_TYPE, "application/json");
        for &(name, value) in headers {
            request = request.header(name, value);
        }
        let response = router
            .oneshot(
                request
                    .body(Body::from(r#"{"id":"draft-1","kind":"service"}"#))
                    .unwrap(),
            )
            .await
            .unwrap();
        let (parts, body) = response.into_parts();
        let body = to_bytes(body, 64 * 1024).await.unwrap();
        (
            parts.status,
            parts.headers,
            serde_json::from_slice(&body).unwrap(),
        )
    }

    #[tokio::test]
    async fn public_preview_keeps_the_browser_projection_and_private_preview_retains_context() {
        let path = "/settings?section=approvals&tab=templates#service-teams";
        let owner = json!({
            "steps": [{"label": "Assign", "person": "Lead", "ownerId": "internal"}],
            "blockers": [],
            "team": "Service Desk",
            "setupPath": path,
            "internal": "discard",
        });
        let (status, headers, body) = send(
            owner.clone(),
            &[
                ("x-erpx-api-transport", "public"),
                ("cookie", "fixture=signed"),
            ],
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(headers[header::CACHE_CONTROL], "private, no-store");
        assert_eq!(
            body,
            json!({"data": {
                "steps": [{"label": "Assign", "person": "Lead"}],
                "blockers": [],
                "team": "Service Desk",
                "setupPath": path,
            }})
        );

        let (status, _, body) = send(owner.clone(), &[("cookie", "fixture=signed")]).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(
            body,
            json!({"data": owner, "context": {"userId": "fixture-a"}})
        );
    }

    #[tokio::test]
    async fn public_preview_rejects_bad_projections_and_keeps_owner_denials() {
        let (status, _, body) = send(
            json!({"steps": [], "blockers": [], "setupPath": "//outside.example"}),
            &[
                ("x-erpx-api-transport", "public"),
                ("cookie", "fixture=signed"),
            ],
        )
        .await;
        assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(body["error"]["code"], "RECORDS_NATIVE_REQUEST_UNAVAILABLE");

        let (status, _, body) = send(
            json!({"steps": [], "blockers": []}),
            &[("x-erpx-api-transport", "public")],
        )
        .await;
        assert_eq!(status, StatusCode::UNAUTHORIZED);
        assert_eq!(body["error"]["code"], "UNAUTHENTICATED");
    }
}
