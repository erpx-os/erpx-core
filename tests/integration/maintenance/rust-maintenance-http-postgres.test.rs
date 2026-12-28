//! Native Maintenance HTTP command over the actual Account session, current
//! IAM and PostgreSQL. Creation and transitions are native owner commands.
#![allow(dead_code)]
#[path = "../../support/finance/review-composition.rs"]
mod review;
use axum::{
    body::{Body, to_bytes},
    http::{Request, StatusCode},
};
use erpx_maintenance_server::public::http::{MaintenanceHttpTarget, maintenance_router};
use erpx_platform_composition::field_service_reservation_read_http::FieldServiceReadScopeHeaders;
use erpx_platform_composition::maintenance::{
    MaintenanceBackend, MaintenanceConfiguration, MaintenanceService,
};
use erpx_platform_shared_server::public::{CompanyId, HoldingId};
use std::sync::Arc;
use tower::ServiceExt;

fn cookie(p: &review::Prepared) -> String {
    format!("__Host-erpx-product={}", p.maker_token.expose())
}

fn request(p: &review::Prepared, body: &str, key: &str) -> Request<Body> {
    Request::builder()
        .method("POST")
        .uri("/api/v1/holdings/acme/maintenance")
        .header("host", "acme.example.test")
        .header("origin", "https://acme.example.test")
        .header("cookie", cookie(p))
        .header("idempotency-key", key)
        .header("x-erpx-context-company", "company")
        .header("x-erpx-context-assignment", "finance-fixture-a")
        .header("x-erpx-context-revision", "7")
        .header("x-erpx-context-assignment-version", "4")
        .header("content-type", "application/json")
        .body(Body::from(body.to_owned()))
        .unwrap()
}

fn get_request(p: &review::Prepared, uri: &str) -> Request<Body> {
    Request::builder()
        .method("GET")
        .uri(uri.to_owned())
        .header("host", "acme.example.test")
        .header("cookie", cookie(p))
        .header("x-erpx-context-company", "company")
        .header("x-erpx-context-assignment", "finance-fixture-a")
        .header("x-erpx-context-revision", "7")
        .header("x-erpx-context-assignment-version", "4")
        .body(Body::empty())
        .unwrap()
}

async fn json(response: axum::response::Response) -> serde_json::Value {
    let bytes = to_bytes(response.into_body(), 1024 * 1024).await.unwrap();
    serde_json::from_slice(&bytes).unwrap_or(serde_json::Value::Null)
}

async fn grant_maintenance(p: &review::Prepared) {
    sqlx::raw_sql(
        "INSERT INTO iam_role_revisions(company_id,role_id,revision,permissions_json,grantable_json,scopes_json,created_by,created_at) \
         VALUES('*','custom_finance_review',2,'[\"finance.read\",\"records.write\",\"records.review\",\"module.maintenance.read\"]','[]','[\"holding\"]','fixture',0);\
         UPDATE iam_roles SET published_revision=2 WHERE company_id='*' AND id='custom_finance_review';\
         UPDATE assignments SET modules_json='[\"finance\",\"maintenance\"]',version=4 WHERE id='finance-fixture-a';\
         UPDATE active_work_contexts SET assignment_version=4 WHERE assignment_id='finance-fixture-a'",
    )
    .execute(p.system.holdings[0].raw())
    .await
    .unwrap();
}

async fn grant_records_read(p: &review::Prepared) {
    sqlx::raw_sql(
        "INSERT INTO iam_role_revisions(company_id,role_id,revision,permissions_json,grantable_json,scopes_json,created_by,created_at) \
         SELECT r.company_id,r.id,r.published_revision+1,v.permissions_json||'[\"records.read\"]'::jsonb,v.grantable_json,v.scopes_json,'fixture',0 \
         FROM iam_roles r JOIN iam_role_revisions v ON v.company_id=r.company_id AND v.role_id=r.id AND v.revision=r.published_revision \
         WHERE r.company_id='*' AND r.id='custom_finance_review' AND NOT (v.permissions_json @> '[\"records.read\"]'::jsonb);\
         UPDATE iam_roles r SET published_revision=(SELECT max(revision) FROM iam_role_revisions v WHERE v.company_id=r.company_id AND v.role_id=r.id) \
         WHERE company_id='*' AND id='custom_finance_review'",
    )
    .execute(p.system.holdings[0].raw())
    .await
    .unwrap();
}

async fn seed_work(p: &review::Prepared) {
    sqlx::raw_sql(
        "INSERT INTO organization_nodes(id,kind,slug,display_name,parent_id,company_id,branch_id,status) \
         VALUES('branch','branch','branch','Branch','company','company','branch','active') ON CONFLICT DO NOTHING;\
         INSERT INTO hr_people(id,user_id,company_id,legal_name,country_code,created_by,created_at,updated_at) \
         VALUES('worker','fixture-a','company','Synthetic Worker','TH','fixture',0,0) ON CONFLICT DO NOTHING;\
         INSERT INTO hr_engagements(id,person_id,company_id,worker_type,employment_type,status,start_date,job_title,currency,created_by,created_at,updated_at) \
         VALUES('engagement','worker','company','employee','salaried','active','2026-01-01','Technician','THB','fixture',0,0) ON CONFLICT DO NOTHING;\
         INSERT INTO iam_members(company_id,user_id,principal_id,person_id,status,login_policy) \
         VALUES('company','fixture-a','local:fixture-a','worker','active','local') ON CONFLICT DO NOTHING;\
         INSERT INTO operational_assets(id,company_id,branch_id,code,name,category,currency,created_by,created_at,updated_at) \
         VALUES('asset','company','branch','SYNTHETIC','Synthetic asset','synthetic','THB','fixture',0,0) ON CONFLICT DO NOTHING;\
         INSERT INTO operational_assets(id,company_id,branch_id,code,name,category,currency,created_by,created_at,updated_at) \
         VALUES('asset-create','company','branch','SYNTHETIC-CREATE','Synthetic create asset','synthetic','THB','fixture',0,0) ON CONFLICT DO NOTHING;\
         INSERT INTO maintenance_work_orders(id,company_id,branch_id,asset_id,title,priority,status,owner_id,created_by,created_at,updated_at,version) \
         VALUES('work','company','branch','asset','Blocked work evidence','normal','in_progress','fixture-a','fixture-a',0,0,1) ON CONFLICT DO NOTHING;\
         INSERT INTO company_package_grants(company_id,package_id,package_version,state,starts_at,ends_at,version,reason,evidence,updated_at) \
         VALUES('company','assets',1,'active',0,3600000000000,1,'Synthetic approved source','public-synthetic-evidence',0),\
               ('company','assets-parts-costs',1,'active',0,3600000000000,1,'Synthetic approved source','public-synthetic-evidence',0) ON CONFLICT DO NOTHING;\
         INSERT INTO company_package_grant_events(id,company_id,package_id,actor_id,request_hash,before_json,after_json,created_at) \
         SELECT 'maintenance-grant-'||package_id,company_id,package_id,'fixture-a','synthetic-request',NULL,jsonb_build_object('companyId',company_id,'packageId',package_id,'packageVersion',package_version,'state',state,'startsAt',starts_at,'endsAt',ends_at,'version',version,'reason',reason,'evidence',evidence),0 \
         FROM company_package_grants WHERE company_id='company' AND package_id IN ('assets','assets-parts-costs') ON CONFLICT DO NOTHING",
    )
    .execute(p.system.holdings[0].raw())
    .await
    .unwrap();
}

fn router(p: &review::Prepared) -> axum::Router {
    let service = MaintenanceService::new(
        p.authorizer.clone(),
        MaintenanceConfiguration::new(
            HoldingId::new("h001").unwrap(),
            CompanyId::new("company").unwrap(),
        ),
        p.system.scenario.clock.clone(),
    );
    let backend = MaintenanceBackend::new(
        Arc::new(review::account::fixture::account::policy()),
        Arc::new(FieldServiceReadScopeHeaders),
        Arc::new(service),
    );
    maintenance_router(vec![MaintenanceHttpTarget {
        host: "acme.example.test".into(),
        holding_slug: "acme".into(),
        origin: "https://acme.example.test".into(),
        backend: Arc::new(backend),
    }])
    .unwrap()
}

#[tokio::test]
async fn maintenance_http_blocks_and_creates_through_the_native_backend() {
    review::account::with_system(|system| async move {
        let p = review::setup_with_finance(system, false).await;
        grant_maintenance(&p).await;
        seed_work(&p).await;
        let app = router(&p);

        let blocked = app
            .clone()
            .oneshot(request(
                &p,
                r#"{"id":"work","action":"block","expectedVersion":1,"reason":"Synthetic independent block evidence"}"#,
                "maintenance-http-block",
            ))
            .await
            .unwrap();
        let blocked_status = blocked.status();
        let blocked = json(blocked).await;
        assert_eq!(blocked_status, StatusCode::OK, "{blocked}");
        assert_eq!(blocked["data"]["id"], "work");
        assert_eq!(blocked["data"]["status"], "blocked");
        assert_eq!(blocked["data"]["version"], 2);

        let persisted: (String, i64) = sqlx::query_as(
            "SELECT status,version FROM maintenance_work_orders WHERE id='work' AND company_id='company'",
        )
        .fetch_one(p.system.holdings[0].raw())
        .await
        .unwrap();
        assert_eq!(persisted, ("blocked".to_owned(), 2));

        let replayed = app
            .clone()
            .oneshot(request(
                &p,
                r#"{"id":"work","action":"block","expectedVersion":1,"reason":"Synthetic independent block evidence"}"#,
                "maintenance-http-block",
            ))
            .await
            .unwrap();
        assert_eq!(replayed.status(), StatusCode::OK);
        assert_eq!(json(replayed).await["data"]["version"], 2);

        let create_body = r#"{"assetId":"asset-create","assetVersion":1,"title":"Native create boundary","priority":"normal","ownerId":"fixture-a","reason":"Synthetic native create evidence"}"#;
        let created = app
            .clone()
            .oneshot(request(&p, create_body, "native-create-1"))
            .await
            .unwrap();
        let created_status = created.status();
        let created = json(created).await;
        assert_eq!(created_status, StatusCode::OK, "{created}");
        assert_eq!(created["data"]["id"], "maintenance-native-create-1");
        assert_eq!(created["data"]["version"], 1);
        assert_eq!(created["data"]["status"], "open");

        let persisted: (String, i64, String, String) = sqlx::query_as(
            "SELECT status,version,owner_id,asset_id FROM maintenance_work_orders \
             WHERE id='maintenance-native-create-1' AND company_id='company'",
        )
        .fetch_one(p.system.holdings[0].raw())
        .await
        .unwrap();
        assert_eq!(
            persisted,
            (
                "open".to_owned(),
                1,
                "fixture-a".to_owned(),
                "asset-create".to_owned()
            )
        );
        let events: Vec<(String, i64)> = sqlx::query_as(
            "SELECT action,version FROM maintenance_work_events \
             WHERE work_order_id='maintenance-native-create-1' ORDER BY version",
        )
        .fetch_all(p.system.holdings[0].raw())
        .await
        .unwrap();
        assert_eq!(events, vec![("create".to_owned(), 1)]);
        let receipts: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM command_receipts WHERE command_id='native-create-1' \
             AND operation='maintenance.create' AND record_id='maintenance-native-create-1' \
             AND actor_id='fixture-a'",
        )
        .fetch_one(p.system.holdings[0].raw())
        .await
        .unwrap();
        assert_eq!(receipts, 1);
        let audits: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM audit_events WHERE command_id='native-create-1' \
             AND action='maintenance.create' AND record_id='maintenance-native-create-1'",
        )
        .fetch_one(p.system.holdings[0].raw())
        .await
        .unwrap();
        assert_eq!(audits, 1);
        let outbox: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM outbox_events WHERE command_id='native-create-1' \
             AND event_type='maintenance.create' AND aggregate_id='maintenance-native-create-1'",
        )
        .fetch_one(p.system.holdings[0].raw())
        .await
        .unwrap();
        assert_eq!(outbox, 1);

        let replayed_create = app
            .clone()
            .oneshot(request(&p, create_body, "native-create-1"))
            .await
            .unwrap();
        assert_eq!(replayed_create.status(), StatusCode::OK);
        assert_eq!(json(replayed_create).await["data"]["version"], 1);
        let replay_receipts: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM command_receipts WHERE command_id='native-create-1' \
             AND operation='maintenance.create' AND record_id='maintenance-native-create-1'",
        )
        .fetch_one(p.system.holdings[0].raw())
        .await
        .unwrap();
        assert_eq!(replay_receipts, 1);

        let duplicate = app
            .clone()
            .oneshot(request(
                &p,
                r#"{"assetId":"asset","assetVersion":1,"title":"Duplicate active work","priority":"normal","ownerId":"fixture-a","reason":"Synthetic active-work refusal"}"#,
                "native-create-duplicate",
            ))
            .await
            .unwrap();
        let duplicate_status = duplicate.status();
        let duplicate = json(duplicate).await;
        assert_eq!(duplicate_status, StatusCode::CONFLICT, "{duplicate}");
        assert_eq!(duplicate["error"]["code"], "MAINTENANCE_ACTIVE_WORK");
        let duplicate_rows: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM maintenance_work_orders WHERE id='maintenance-native-create-duplicate'",
        )
        .fetch_one(p.system.holdings[0].raw())
        .await
        .unwrap();
        assert_eq!(duplicate_rows, 0);
    })
    .await;
}

#[tokio::test]
async fn maintenance_http_completion_persists_and_downtime_evidence_reads_back() {
    review::account::with_system(|system| async move {
        let p = review::setup_with_finance(system, false).await;
        grant_maintenance(&p).await;
        grant_records_read(&p).await;
        seed_work(&p).await;
        sqlx::query(
            "UPDATE maintenance_work_orders SET downtime_started_at=1000 \
             WHERE id='work' AND company_id='company' AND status='in_progress'",
        )
        .execute(p.system.holdings[0].raw())
        .await
        .unwrap();
        let app = router(&p);
        let key = "maintenance-http-complete-downtime";
        let complete_body = r#"{"id":"work","action":"complete","expectedVersion":1,"reason":"Synthetic completion evidence","resultingCondition":"good","evidence":"Synthetic completed work evidence"}"#;

        let before = app
            .clone()
            .oneshot(get_request(
                &p,
                "/api/v1/holdings/acme/maintenance/downtime-evidence?from=0&to=2000&query=Blocked&limit=10&recordId=work",
            ))
            .await
            .unwrap();
        let before_status = before.status();
        let before = json(before).await;
        assert_eq!(before_status, StatusCode::OK, "{before}");
        assert_eq!(before["data"], serde_json::json!([]), "{before}");

        let completed = app
            .clone()
            .oneshot(request(&p, complete_body, key))
            .await
            .unwrap();
        let completed_status = completed.status();
        let completed = json(completed).await;
        assert_eq!(completed_status, StatusCode::OK, "{completed}");
        assert_eq!(completed["data"]["id"], "work");
        assert_eq!(completed["data"]["status"], "completed");
        assert_eq!(completed["data"]["version"], 2);

        let persisted: (String, i64, String, String, Option<i64>, Option<i64>) =
            sqlx::query_as(
                "SELECT status,version,resulting_condition,completion_evidence,downtime_started_at,downtime_ended_at \
                 FROM maintenance_work_orders WHERE id='work' AND company_id='company'",
            )
            .fetch_one(p.system.holdings[0].raw())
            .await
            .unwrap();
        let ended = persisted.5.expect("completion writes downtime_ended_at");
        assert!(ended > 1000, "downtime_ended_at {ended} must follow start 1000");
        assert_eq!(
            persisted,
            (
                "completed".to_owned(),
                2,
                "good".to_owned(),
                "Synthetic completed work evidence".to_owned(),
                Some(1000),
                Some(ended),
            )
        );
        let receipts: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM command_receipts WHERE command_id=$1 \
             AND operation='maintenance.complete' AND record_id='work' AND actor_id='fixture-a'",
        )
        .bind(key)
        .fetch_one(p.system.holdings[0].raw())
        .await
        .unwrap();
        assert_eq!(receipts, 1);
        let audits: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM audit_events WHERE command_id=$1 AND record_id='work'",
        )
        .bind(key)
        .fetch_one(p.system.holdings[0].raw())
        .await
        .unwrap();
        assert_eq!(audits, 1);
        let outbox: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM outbox_events WHERE command_id=$1 \
             AND event_type='maintenance.complete' AND aggregate_id='work'",
        )
        .bind(key)
        .fetch_one(p.system.holdings[0].raw())
        .await
        .unwrap();
        assert_eq!(outbox, 1);
        let events: Vec<i64> = sqlx::query_scalar(
            "SELECT downtime_ended_at FROM maintenance_work_events \
             WHERE work_order_id='work' AND downtime_ended_at IS NOT NULL",
        )
        .fetch_all(p.system.holdings[0].raw())
        .await
        .unwrap();
        assert_eq!(events, vec![ended]);

        let replayed = app
            .clone()
            .oneshot(request(&p, complete_body, key))
            .await
            .unwrap();
        assert_eq!(replayed.status(), StatusCode::OK);
        let replayed = json(replayed).await;
        assert_eq!(replayed["data"]["version"], 2);
        let replay_receipts: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM command_receipts WHERE command_id=$1 \
             AND operation='maintenance.complete' AND record_id='work'",
        )
        .bind(key)
        .fetch_one(p.system.holdings[0].raw())
        .await
        .unwrap();
        assert_eq!(replay_receipts, 1);
        let replay_ended: Option<i64> = sqlx::query_scalar(
            "SELECT downtime_ended_at FROM maintenance_work_orders WHERE id='work'",
        )
        .fetch_one(p.system.holdings[0].raw())
        .await
        .unwrap();
        assert_eq!(replay_ended, Some(ended));

        let evidence_uri = format!(
            "/api/v1/holdings/acme/maintenance/downtime-evidence?from=0&to={}&query=Blocked&limit=10&recordId=work",
            ended + 1000
        );
        let evidence = app
            .clone()
            .oneshot(get_request(&p, &evidence_uri))
            .await
            .unwrap();
        let evidence_status = evidence.status();
        let evidence = json(evidence).await;
        assert_eq!(evidence_status, StatusCode::OK, "{evidence}");
        let rows = evidence["data"].as_array().expect("downtime data array");
        assert_eq!(rows.len(), 1, "{evidence}");
        assert_eq!(rows[0]["id"], "work");
        assert_eq!(rows[0]["version"], "2");
        assert_eq!(rows[0]["status"], "completed");
        assert_eq!(rows[0]["title"], "Blocked work evidence");
        assert_eq!(rows[0]["asset_code"], "SYNTHETIC");
        assert_eq!(rows[0]["downtime_started_at"], "1000");
        assert_eq!(rows[0]["downtime_ended_at"], ended.to_string());

        let detail = app
            .clone()
            .oneshot(get_request(
                &p,
                "/api/v1/holdings/acme/maintenance?id=work",
            ))
            .await
            .unwrap();
        let detail_status = detail.status();
        let detail = json(detail).await;
        assert_eq!(detail_status, StatusCode::OK, "{detail}");
        assert_eq!(detail["data"]["work"]["id"], "work");
        assert_eq!(detail["data"]["work"]["status"], "completed");
        assert_eq!(detail["data"]["work"]["version"], 2);
        assert_eq!(detail["data"]["work"]["resulting_condition"], "good");
        assert_eq!(
            detail["data"]["work"]["completion_evidence"],
            "Synthetic completed work evidence"
        );
        assert_eq!(detail["data"]["work"]["downtime_started_at"], 1000);
        assert_eq!(detail["data"]["work"]["downtime_ended_at"], ended);
    })
    .await;
}

#[tokio::test]
async fn maintenance_http_block_resume_readback_preserves_reason_and_revokes_block() {
    review::account::with_system(|system| async move {
        let p = review::setup_with_finance(system, false).await;
        grant_maintenance(&p).await;
        grant_records_read(&p).await;
        seed_work(&p).await;
        let app = router(&p);
        let block_reason = "Synthetic waiting-on-seal block reason";
        let resume_reason = "Synthetic seal fitted resume reason";

        let blocked = app
            .clone()
            .oneshot(request(
                &p,
                &format!(
                    r#"{{"id":"work","action":"block","expectedVersion":1,"reason":"{block_reason}"}}"#
                ),
                "maintenance-http-block-readback",
            ))
            .await
            .unwrap();
        let blocked_status = blocked.status();
        let blocked = json(blocked).await;
        assert_eq!(blocked_status, StatusCode::OK, "{blocked}");
        assert_eq!(blocked["data"]["status"], "blocked");
        assert_eq!(blocked["data"]["version"], 2);
        assert_eq!(blocked["data"]["blocked_reason"], block_reason);

        let detail = app.clone().oneshot(get_request(&p, "/api/v1/holdings/acme/maintenance?id=work")).await.unwrap();
        let detail_status = detail.status();
        let detail = json(detail).await;
        assert_eq!(detail_status, StatusCode::OK, "{detail}");
        assert_eq!(detail["data"]["work"]["status"], "blocked");
        assert_eq!(detail["data"]["work"]["version"], 2);
        assert_eq!(detail["data"]["work"]["blocked_reason"], block_reason);
        let history = detail["data"]["history"].as_array().unwrap();
        assert_eq!(history.len(), 1);
        assert_eq!(history[0]["action"], "block");
        assert_eq!(history[0]["reason"], block_reason);
        assert_eq!(history[0]["status"], "blocked");
        assert_eq!(history[0]["version"], 2);

        let resumed = app
            .clone()
            .oneshot(request(
                &p,
                &format!(
                    r#"{{"id":"work","action":"resume","expectedVersion":2,"reason":"{resume_reason}"}}"#
                ),
                "maintenance-http-resume-readback",
            ))
            .await
            .unwrap();
        let resumed_status = resumed.status();
        let resumed = json(resumed).await;
        assert_eq!(resumed_status, StatusCode::OK, "{resumed}");
        assert_eq!(resumed["data"]["status"], "in_progress");
        assert_eq!(resumed["data"]["version"], 3);
        assert!(resumed["data"]["blocked_reason"].is_null(), "{resumed}");

        let detail = app.clone().oneshot(get_request(&p, "/api/v1/holdings/acme/maintenance?id=work")).await.unwrap();
        let detail_status = detail.status();
        let detail = json(detail).await;
        assert_eq!(detail_status, StatusCode::OK, "{detail}");
        assert_eq!(detail["data"]["work"]["status"], "in_progress");
        assert_eq!(detail["data"]["work"]["version"], 3);
        assert!(detail["data"]["work"]["blocked_reason"].is_null(), "{detail}");
        let history = detail["data"]["history"].as_array().unwrap();
        let actions: Vec<_> = history.iter().map(|event| event["action"].as_str().unwrap()).collect();
        let reasons: Vec<_> = history.iter().map(|event| event["reason"].as_str().unwrap()).collect();
        assert_eq!(actions, vec!["block", "resume"]);
        assert_eq!(reasons, vec![block_reason, resume_reason]);

        let persisted: (String, i64, Option<String>) = sqlx::query_as(
            "SELECT status,version,blocked_reason FROM maintenance_work_orders WHERE id='work' AND company_id='company'",
        )
        .fetch_one(p.system.holdings[0].raw())
        .await
        .unwrap();
        assert_eq!(persisted, ("in_progress".to_owned(), 3, None));
        let events: Vec<(String, String, i64)> = sqlx::query_as(
            "SELECT action,reason,version FROM maintenance_work_events WHERE work_order_id='work' ORDER BY version",
        )
        .fetch_all(p.system.holdings[0].raw())
        .await
        .unwrap();
        assert_eq!(
            events,
            vec![
                ("block".to_owned(), block_reason.to_owned(), 2),
                ("resume".to_owned(), resume_reason.to_owned(), 3),
            ]
        );
    })
    .await;
}
