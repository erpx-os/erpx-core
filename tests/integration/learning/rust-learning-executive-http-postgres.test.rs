//! Signed Learning executive reads through the composed owner router and PostgreSQL.
#![allow(dead_code)]
#[path = "../../support/rust-account-revocation.rs"]
mod account;

use axum::{
    Router,
    body::{Body, to_bytes},
    http::{Request, StatusCode},
};
use erpx_identity_access_server::public::effective_authority::HoldingWorkAuthorizer;
use erpx_learning_server::public::learning_http::{LearningHttpTarget, learning_http_router};
use erpx_platform_composition::{
    finance_journal_detail_http::FinanceJournalReadScopeHeaders,
    learning::{LearningBackend, LearningConfiguration, LearningService},
};
use erpx_platform_shared_server::public::{Clock, CompanyId, HoldingId};
use serde_json::{Value, json};
use std::{collections::BTreeSet, sync::Arc, time::Duration};
use tower::ServiceExt;

const HOST: &str = "acme.example.test";
const ORIGIN: &str = "https://acme.example.test";
const FROM: i64 = 1_735_689_600_000;

async fn send(
    router: &Router,
    cookie: Option<&str>,
    company: &str,
    assignment: &str,
    revision: &str,
    origin: &str,
    body: &Value,
) -> (StatusCode, Value) {
    let request = Request::builder()
        .method("POST")
        .uri("/api/v1/holdings/acme/learning/executive-metric")
        .header("host", HOST)
        .header("origin", origin)
        .header("content-type", "application/json")
        .header("x-erpx-context-company", company)
        .header("x-erpx-context-assignment", assignment)
        .header("x-erpx-context-assignment-version", "3")
        .header("x-erpx-context-revision", revision);
    let request = match cookie {
        Some(cookie) => request.header("cookie", cookie),
        None => request,
    };
    let response = tokio::time::timeout(
        Duration::from_secs(8),
        router
            .clone()
            .oneshot(request.body(Body::from(body.to_string())).unwrap()),
    )
    .await
    .expect("signed Learning request exceeded its test deadline")
    .unwrap();
    let status = response.status();
    let bytes = to_bytes(response.into_body(), 1024 * 1024).await.unwrap();
    (status, serde_json::from_slice(&bytes).unwrap())
}

#[tokio::test]
async fn signed_learning_executive_reads_persisted_metrics_and_confines_sources() {
    account::with_system(|system| async move {
        let central = account::login(&system, "a@example.test", None).await;
        let child = account::child(&system, &central, account::ACME).await;
        let cookie = format!("__Host-erpx-product={}", child.token.expose());
        let pool = &system.holdings[0];
        let clock = system.scenario.clock.clone();
        let now = clock.now().get();
        let mut tx = pool.raw().begin().await.unwrap();

        sqlx::raw_sql(
            r#"
            INSERT INTO organization_nodes(id,kind,slug,display_name,parent_id,company_id,branch_id,status)
            VALUES('company','company','acme','Synthetic Acme',NULL,'company',NULL,'active');
            INSERT INTO organization_nodes(id,kind,slug,display_name,parent_id,company_id,branch_id,status)
            VALUES('company2','company','acme-second','Synthetic Acme Second',NULL,'company2',NULL,'active');
            INSERT INTO iam_roles(company_id,id,name,built_in,published_revision,status)
            VALUES('*','custom_learning_reader','Synthetic Learning reader',false,1,'active');
            INSERT INTO iam_role_revisions(company_id,role_id,revision,permissions_json,grantable_json,scopes_json,created_by,created_at)
            VALUES('*','custom_learning_reader',1,'["records.read","module.learning.read"]','[]','["holding"]','fixture',0);
            INSERT INTO learning_courses(id,company_id,title,description,provider,duration_minutes,required_for,status,created_by,reviewed_by,reviewed_at,version,created_at,updated_at) VALUES
            ('course-own','company','Synthetic training','Training','Synthetic Academy',45,'operator','published','fixture-a','fixture-b',1,2,0,1),
            ('course-second','company2','Second company training','Training','Synthetic Academy',45,'operator','published','fixture-a','fixture-b',1,2,0,1),
            ('course-foreign','foreign','Other Company training','Training','Synthetic Academy',45,'operator','published','fixture-a','fixture-b',1,2,0,1);
            INSERT INTO learning_assignments(id,company_id,branch_id,department_id,course_id,course_version,learner_id,due_date,status,created_by,created_at,updated_at) VALUES
            ('learning-own','company','branch-local','department-local','course-own',2,'fixture-a','2025-01-01','assigned','fixture-b',0,0),
            ('learning-second','company2','branch-second','department-second','course-second',2,'fixture-a','2025-01-01','assigned','fixture-b',0,0),
            ('learning-foreign','foreign','branch-foreign','department-foreign','course-foreign',2,'fixture-a','2025-01-01','assigned','fixture-b',0,0);
            UPDATE learning_assignments SET result_evidence='Private training evidence' WHERE id='learning-own';
            "#,
        )
        .execute(&mut *tx)
        .await
        .unwrap();
        sqlx::query(
            r#"INSERT INTO assignments(id,user_id,role,modules_json,company_id,valid_from,valid_until,version,scope_kind)
            VALUES('learning-assignment','fixture-a','custom_learning_reader','["learning"]','company',$1,$2,3,'holding')"#,
        )
        .bind(now - 1000)
        .bind(now + 3_600_000)
        .execute(&mut *tx)
        .await
        .unwrap();
        sqlx::query(
            r#"INSERT INTO assignments(id,user_id,role,modules_json,company_id,valid_from,valid_until,version,scope_kind)
            VALUES('learning-assignment-2','fixture-a','custom_learning_reader','["learning"]','company2',$1,$2,3,'holding')"#,
        )
        .bind(now - 1000)
        .bind(now + 3_600_000)
        .execute(&mut *tx)
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO active_work_contexts(session_id,user_id,company_id,assignment_id,assignment_version,revision,expires_at,updated_at)
             VALUES($1,'fixture-a','company','learning-assignment',3,7,$2,$3)",
        )
        .bind(&child.result.session_id)
        .bind(now + 3_600_000)
        .bind(now)
        .execute(&mut *tx)
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO active_work_contexts(session_id,user_id,company_id,assignment_id,assignment_version,revision,expires_at,updated_at)
             VALUES($1,'fixture-a','company2','learning-assignment-2',3,7,$2,$3)",
        )
        .bind(&child.result.session_id)
        .bind(now + 3_600_000)
        .bind(now)
        .execute(&mut *tx)
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO learning_assignment_events(id,assignment_id,version,action,actor_id,reason,status,created_at) VALUES
             ('learning-own-complete','learning-own',2,'complete','fixture-b','completed','completed',$1),
             ('learning-foreign-complete','learning-foreign',2,'complete','fixture-b','completed','completed',$1)",
        )
        .bind(FROM)
        .execute(&mut *tx)
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO learning_assignment_events(id,assignment_id,version,action,actor_id,reason,status,created_at) VALUES
             ('learning-second-complete','learning-second',2,'complete','fixture-b','completed','completed',$1)",
        )
        .bind(FROM + 31 * 86_400_000)
        .execute(&mut *tx)
        .await
        .unwrap();
        // Use retained purchase evidence so ambient package enforcement can stay enabled.
        sqlx::query(
            "INSERT INTO company_package_grants(company_id,package_id,package_version,state,starts_at,ends_at,version,reason,evidence,updated_at)
             VALUES('company','learn',1,'active',0,$1,1,'Synthetic Learning purchase','Public synthetic evidence',$2)",
        )
        .bind(now + 3_600_000)
        .bind(now)
        .execute(&mut *tx)
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO company_package_grant_events(id,company_id,package_id,actor_id,request_hash,before_json,after_json,created_at)
             SELECT 'learning-test-purchase',company_id,package_id,'fixture-a','synthetic-request',NULL,
              jsonb_build_object('companyId',company_id,'packageId',package_id,'packageVersion',package_version,'state',state,
                  'startsAt',starts_at,'endsAt',ends_at,'version',version,'reason',reason,'evidence',evidence),$1
             FROM company_package_grants WHERE company_id='company' AND package_id='learn'",
        )
        .bind(now)
        .execute(&mut *tx)
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO company_package_grants(company_id,package_id,package_version,state,starts_at,ends_at,version,reason,evidence,updated_at)
             VALUES('company2','learn',1,'active',0,$1,1,'Synthetic Learning purchase','Public synthetic evidence',$2)",
        )
        .bind(now + 3_600_000)
        .bind(now)
        .execute(&mut *tx)
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO company_package_grant_events(id,company_id,package_id,actor_id,request_hash,before_json,after_json,created_at)
             SELECT 'learning-test-purchase-2',company_id,package_id,'fixture-a','synthetic-request',NULL,
              jsonb_build_object('companyId',company_id,'packageId',package_id,'packageVersion',package_version,'state',state,
                  'startsAt',starts_at,'endsAt',ends_at,'version',version,'reason',reason,'evidence',evidence),$1
             FROM company_package_grants WHERE company_id='company2' AND package_id='learn'",
        )
        .bind(now)
        .execute(&mut *tx)
        .await
        .unwrap();
        tx.commit().await.unwrap();

        let policy = account::fixture::account::policy();
        let holding = HoldingId::new("h001").unwrap();
        let authorizer = HoldingWorkAuthorizer::new(
            system.control.clone(),
            pool.clone(),
            holding.clone(),
            policy.clone(),
            clock.clone(),
            account::fixture::account::holding_registry(),
        )
        .unwrap();
        let backend = LearningBackend::new(
            Arc::new(policy),
            Arc::new(FinanceJournalReadScopeHeaders),
            Arc::new(LearningService::new(
                Arc::new(authorizer),
                LearningConfiguration::with_companies(
                    holding,
                    BTreeSet::from([
                        CompanyId::new("company").unwrap(),
                        CompanyId::new("company2").unwrap(),
                    ]),
                    true,
                ),
                clock,
            )),
        );
        let router = learning_http_router(vec![LearningHttpTarget {
            host: HOST.into(),
            holding_slug: "acme".into(),
            origin: ORIGIN.into(),
            backend: Arc::new(backend),
        }])
        .unwrap();

        let metric = json!({
            "metric": "learning-completions",
            "breakdown": "month",
            "from": FROM,
            "toExclusive": FROM + 86_400_000,
        });
        let (status, payload) = send(&router, Some(&cookie), "company", "learning-assignment", "7", ORIGIN, &metric).await;
        assert_eq!(status, StatusCode::OK, "{payload}");
        assert_eq!(payload["data"], json!([{"label": "2025-01", "value": "1"}]));
        assert_eq!(payload["context"]["userId"], "fixture-a");
        assert_eq!(payload["context"]["assignmentId"], "learning-assignment");
        assert_eq!(payload["context"]["revision"], 7);

        let mut access = metric.clone();
        access["accessOnly"] = json!(true);
        let (status, payload) = send(&router, Some(&cookie), "company", "learning-assignment", "7", ORIGIN, &access).await;
        assert_eq!(status, StatusCode::OK, "{payload}");
        assert_eq!(payload["data"], json!({"available": true}));

        let mut drill = metric.clone();
        drill["source"] = json!({"label":"2025-01","page":1});
        let (status, payload) = send(&router, Some(&cookie), "company", "learning-assignment", "7", ORIGIN, &drill).await;
        assert_eq!(status, StatusCode::OK, "{payload}");
        assert_eq!(payload["data"], json!({
            "rows": [{
                "id":"learning-own",
                "facts":{"id":"learning-own","due_date":"2025-01-01","status":"assigned","version":1,"created_at":0,"updated_at":0},
                "owner_id":"learning-own","owner_kind":"learning_assignment","owner_args":null
            }],
            "page":1,
            "hasNext":false,
        }));

        drill["source"]["recordId"] = json!("learning-foreign");
        let (status, payload) = send(&router, Some(&cookie), "company", "learning-assignment", "7", ORIGIN, &drill).await;
        assert_eq!(status, StatusCode::OK, "{payload}");
        assert_eq!(payload["data"]["rows"], json!([]));

        let overdue = json!({
            "metric": "overdue-required-learning",
            "breakdown": "default",
        });
        let (status, payload) = send(&router, Some(&cookie), "company", "learning-assignment", "7", ORIGIN, &overdue).await;
        assert_eq!(status, StatusCode::OK, "{payload}");
        assert_eq!(
            payload["data"],
            json!([{"label": "Synthetic training", "value": "1"}]),
        );

        let mut overdue_access = overdue.clone();
        overdue_access["accessOnly"] = json!(true);
        let (status, payload) = send(&router, Some(&cookie), "company", "learning-assignment", "7", ORIGIN, &overdue_access).await;
        assert_eq!(status, StatusCode::OK, "{payload}");
        assert_eq!(payload["data"], json!({"available": true}));

        let mut overdue_drill = overdue.clone();
        overdue_drill["source"] = json!({"label": "Synthetic training", "page": 1});
        let (status, payload) = send(&router, Some(&cookie), "company", "learning-assignment", "7", ORIGIN, &overdue_drill).await;
        assert_eq!(status, StatusCode::OK, "{payload}");
        assert_eq!(payload["data"], json!({
            "rows": [{
                "id": "learning-own",
                "facts": {"id": "learning-own", "due_date": "2025-01-01", "status": "assigned", "version": 1, "created_at": 0, "updated_at": 0},
                "owner_id": "learning-own", "owner_kind": "learning_assignment", "owner_args": null
            }],
            "page": 1,
            "hasNext": false,
        }));

        let second_metric = json!({
            "metric": "learning-completions",
            "breakdown": "month",
            "from": FROM + 31 * 86_400_000,
            "toExclusive": FROM + 32 * 86_400_000,
        });
        let (status, payload) = send(
            &router,
            Some(&cookie),
            "company2",
            "learning-assignment-2",
            "7",
            ORIGIN,
            &second_metric,
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{payload}");
        assert_eq!(payload["data"], json!([{"label": "2025-02", "value": "1"}]));
        assert_eq!(payload["context"]["companyId"], "company2");
        assert_eq!(payload["context"]["assignmentId"], "learning-assignment-2");
        assert_eq!(payload["context"]["userId"], "fixture-a");
        assert_eq!(payload["context"]["revision"], 7);

        let (status, payload) = send(
            &router,
            Some(&cookie),
            "company2",
            "learning-assignment-2",
            "7",
            ORIGIN,
            &metric,
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{payload}");
        assert_eq!(payload["data"], json!([]));

        let mut second_access = second_metric.clone();
        second_access["accessOnly"] = json!(true);
        let (status, payload) = send(
            &router,
            Some(&cookie),
            "company2",
            "learning-assignment-2",
            "7",
            ORIGIN,
            &second_access,
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{payload}");
        assert_eq!(payload["data"], json!({"available": true}));

        let mut second_drill = second_metric.clone();
        second_drill["source"] = json!({"label": "2025-02", "page": 1});
        let (status, payload) = send(
            &router,
            Some(&cookie),
            "company2",
            "learning-assignment-2",
            "7",
            ORIGIN,
            &second_drill,
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{payload}");
        assert_eq!(payload["data"], json!({
            "rows": [{
                "id": "learning-second",
                "facts": {"id": "learning-second", "due_date": "2025-01-01", "status": "assigned", "version": 1, "created_at": 0, "updated_at": 0},
                "owner_id": "learning-second", "owner_kind": "learning_assignment", "owner_args": null
            }],
            "page": 1,
            "hasNext": false,
        }));

        second_drill["source"]["recordId"] = json!("learning-own");
        let (status, payload) = send(
            &router,
            Some(&cookie),
            "company2",
            "learning-assignment-2",
            "7",
            ORIGIN,
            &second_drill,
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{payload}");
        assert_eq!(payload["data"]["rows"], json!([]));

        let second_overdue = json!({
            "metric": "overdue-required-learning",
            "breakdown": "default",
        });
        let (status, payload) = send(
            &router,
            Some(&cookie),
            "company2",
            "learning-assignment-2",
            "7",
            ORIGIN,
            &second_overdue,
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{payload}");
        assert_eq!(
            payload["data"],
            json!([{"label": "Second company training", "value": "1"}]),
        );

        let mut second_overdue_drill = second_overdue.clone();
        second_overdue_drill["source"] = json!({"label": "Second company training", "page": 1});
        let (status, payload) = send(
            &router,
            Some(&cookie),
            "company2",
            "learning-assignment-2",
            "7",
            ORIGIN,
            &second_overdue_drill,
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{payload}");
        assert_eq!(payload["data"], json!({
            "rows": [{
                "id": "learning-second",
                "facts": {"id": "learning-second", "due_date": "2025-01-01", "status": "assigned", "version": 1, "created_at": 0, "updated_at": 0},
                "owner_id": "learning-second", "owner_kind": "learning_assignment", "owner_args": null
            }],
            "page": 1,
            "hasNext": false,
        }));

        let (status, payload) = send(
            &router,
            Some(&cookie),
            "company2",
            "learning-assignment-2",
            "6",
            ORIGIN,
            &second_metric,
        )
        .await;
        assert_eq!(status, StatusCode::CONFLICT, "{payload}");
        assert!(payload.get("data").is_none(), "{payload}");

        let (status, payload) = send(
            &router,
            Some(&cookie),
            "company3",
            "learning-assignment-2",
            "7",
            ORIGIN,
            &second_metric,
        )
        .await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{payload}");
        assert_eq!(payload["error"]["code"], "LEARNING_SCOPE_REQUIRED");
        assert!(payload.get("data").is_none(), "{payload}");

        for (credential, company, revision, origin, expected) in [
            (None, "company", "7", ORIGIN, StatusCode::UNAUTHORIZED),
            (Some(cookie.as_str()), "company", "6", ORIGIN, StatusCode::CONFLICT),
            (Some(cookie.as_str()), "foreign", "7", ORIGIN, StatusCode::FORBIDDEN),
            (Some(cookie.as_str()), "company", "7", "https://northstar.example.test", StatusCode::FORBIDDEN),
        ] {
            let (status, payload) = send(&router, credential, company, "learning-assignment", revision, origin, &metric).await;
            assert_eq!(status, expected, "{payload}");
            assert!(payload.get("data").is_none(), "{payload}");
        }
    })
    .await;
}
