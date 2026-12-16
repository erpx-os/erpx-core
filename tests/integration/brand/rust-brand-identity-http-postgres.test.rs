//! Native Brand HTTP ingress over the actual Account session and current IAM
//! authority. Exercises GET workspace, POST draft save and closed failures.
#![allow(dead_code)]
#[path = "../../support/runtime/private-session-config.rs"]
mod private_fixture;
#[path = "../../support/finance/review-composition.rs"]
mod review;
use axum::{
    body::{Body, to_bytes},
    http::{Request, StatusCode},
};
use erpx_identity_access_server::public::SystemAuthenticationSecrets;
use erpx_identity_access_server::public::account_holding_bindings::{
    ConfiguredAccountHolding, ConfiguredHoldingRegistry,
};
use erpx_identity_access_server::public::work_context::HoldingWorkspaceRequest;
use erpx_platform_composition::brand_identity::{BrandIdentityConfiguration, BrandIdentityService};
use erpx_platform_composition::brand_identity_http::{BrandIdentityTarget, brand_identity_router};
use erpx_platform_composition::field_service_reservation_read_http::FieldServiceReadScopeHeaders;
use erpx_platform_composition::private_development_api::{
    DevelopmentApiConfiguration, assemble_development_api,
};
use erpx_platform_shared_server::public::{Clock, CompanyId, HoldingId};
use std::sync::Arc;
use tower::ServiceExt;

fn owned_maker(
    p: &review::Prepared,
) -> impl FnOnce() -> Result<HoldingWorkspaceRequest, erpx_platform_shared_server::public::BusinessError>
+ Send
+ 'static {
    let request = p.maker_selection.clone();
    move || Ok(request)
}

async fn seed(p: &review::Prepared) {
    let pool = &p.system.holdings[0];
    let now = p.system.scenario.clock.now().get();
    let expires = now + 3_600_000;
    sqlx::raw_sql(
        "INSERT INTO iam_roles(company_id,id,name,built_in,published_revision,status)VALUES('*','custom_brand_manager','Synthetic Brand manager',false,1,'active') ON CONFLICT DO NOTHING;\
         INSERT INTO iam_role_revisions(company_id,role_id,revision,permissions_json,grantable_json,scopes_json,created_by,created_at)VALUES('*','custom_brand_manager',1,'[\"records.read\",\"organization.manage\",\"company.owner\",\"module.brand.read\"]','[]','[\"holding\"]','synthetic-fixture',0) ON CONFLICT DO NOTHING;",
    )
    .execute(pool.raw())
    .await
    .unwrap();
    sqlx::raw_sql(
        "INSERT INTO hr_people(id,user_id,company_id,legal_name,country_code,status,version,created_by,created_at,updated_at)VALUES('brand-person-a','fixture-a','company','Synthetic Brand manager','TH','active',1,'synthetic-fixture',0,0) ON CONFLICT DO NOTHING;\
         INSERT INTO hr_engagements(id,person_id,company_id,worker_type,employment_type,status,start_date,end_date,job_title,currency,version,created_by,created_at,updated_at)VALUES('brand-engagement-a','brand-person-a','company','employee','salaried','active','2026-01-01',NULL,'Brand manager','THB',1,'synthetic-fixture',0,0) ON CONFLICT DO NOTHING;\
         INSERT INTO iam_members(company_id,user_id,principal_id,person_id,status,login_policy,version)VALUES('company','fixture-a','local:fixture-a','brand-person-a','active','local',1) ON CONFLICT DO NOTHING;",
    )
    .execute(pool.raw())
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO assignments(id,user_id,role,modules_json,company_id,valid_from,valid_until,version,scope_kind)\
         VALUES('brand-fixture-a','fixture-a','custom_brand_manager','[\"brand\"]','company',$1,$2,3,'holding')",
    )
    .bind(0_i64)
    .bind(9_007_199_254_740_991_i64)
    .execute(pool.raw())
    .await
    .unwrap();
    sqlx::query(
        "UPDATE active_work_contexts SET assignment_id='brand-fixture-a',assignment_version=3,revision=7,expires_at=$1,updated_at=$2 WHERE user_id='fixture-a'",
    )
    .bind(expires)
    .bind(now)
    .execute(pool.raw())
    .await
    .unwrap();
    let checks: (bool, bool, bool) = sqlx::query_as(
        "SELECT iam_assignment_active('brand-fixture-a',$1), \
         iam_principal_active('fixture-a','company',$1), \
         iam_role_allows('custom_brand_manager','company','organization.manage')",
    )
    .bind(now)
    .fetch_one(pool.raw())
    .await
    .unwrap();
    eprintln!("BRAND_AUTHORITY_CHECKS {checks:?}");
}

fn router(p: &review::Prepared) -> axum::Router {
    let service = BrandIdentityService::new(
        p.authorizer.clone(),
        BrandIdentityConfiguration::new(
            HoldingId::new("h001").unwrap(),
            CompanyId::new("company").unwrap(),
        ),
        p.system.scenario.clock.clone(),
    );
    let policy = review::account::fixture::account::policy();
    let registry = ConfiguredHoldingRegistry::new(
        &policy,
        vec![
            ConfiguredAccountHolding {
                holding_id: HoldingId::new("h001").unwrap(),
                slug: "acme".into(),
                write_binding: "HOLDING_H001_DB".into(),
                read_binding: "HOLDING_H001_READ_DB".into(),
                files_binding: "HOLDING_H001_FILES".into(),
            },
            ConfiguredAccountHolding {
                holding_id: HoldingId::new("h002").unwrap(),
                slug: "northstar".into(),
                write_binding: "HOLDING_H002_DB".into(),
                read_binding: "HOLDING_H002_READ_DB".into(),
                files_binding: "HOLDING_H002_FILES".into(),
            },
        ],
    )
    .unwrap();
    brand_identity_router(
        Arc::new(policy),
        Arc::new(registry),
        Arc::new(FieldServiceReadScopeHeaders),
        vec![BrandIdentityTarget {
            host: "acme.example.test".into(),
            holding_slug: "acme".into(),
            service: Arc::new(service),
        }],
    )
    .unwrap()
}

fn cookie(p: &review::Prepared) -> String {
    format!("__Host-erpx-product={}", p.maker_token.expose())
}

#[tokio::test]
async fn brand_http_reads_and_saves_a_draft_under_normal_session_authority() {
    review::account::with_system(|system| async move {
        let p = review::setup_with_finance(system, false).await;
        seed(&p).await;
        let app = router(&p);
        let request = Request::builder()
            .method("GET")
            .uri("/api/v1/holdings/acme/brand")
            .header("host", "acme.example.test")
            .header("cookie", cookie(&p))
            .header("x-erpx-context-company", "company")
            .header("x-erpx-context-assignment", "brand-fixture-a")
            .header("x-erpx-context-revision", "7")
            .header("x-erpx-context-assignment-version", "3")
            .body(Body::empty())
            .unwrap();
        let response = app.clone().oneshot(request).await.unwrap();
        let status = response.status();
        let body = to_bytes(response.into_body(), 64 * 1024).await.unwrap();
        let value: serde_json::Value = serde_json::from_slice(&body).unwrap();
        if status != StatusCode::OK { panic!("brand read failed: {value}"); }
        assert_eq!(value["data"]["drafts"].as_array().unwrap().len(), 0);
        assert_eq!(value["data"]["initial"]["identity"]["shortName"], "Synthetic Acme");
        assert_eq!(value["context"]["companyId"], "company");
        sqlx::query(
            "INSERT INTO storefront_app_brands(company_id,short_name,accent_color,updated_by,updated_at) \
             VALUES('company','Branding owned','#123456','fixture',1)",
        )
        .execute(p.system.holdings[0].raw())
        .await
        .unwrap();

        let save = Request::builder()
            .method("POST")
            .uri("/api/v1/holdings/acme/brand")
            .header("host", "acme.example.test")
            .header("cookie", cookie(&p))
            .header("origin", "https://acme.example.test")
            .header("idempotency-key", "brand-http-save-1")
            .header("x-erpx-context-company", "company")
            .header("x-erpx-context-assignment", "brand-fixture-a")
            .header("x-erpx-context-revision", "7")
            .header("x-erpx-context-assignment-version", "3")
            .header("content-type", "application/json")
            .body(Body::from(
                r##"{"action":"save","expectedPublishedVersion":0,"identity":{"identity":{"shortName":"Acme HTTP","tagline":"Native brand"},"visual":{"accentColor":"#224488","logoPublicationId":null}},"reason":"Prepare the current storefront identity."}"##,
            ))
            .unwrap();
        let response = app.clone().oneshot(save).await.unwrap();
        let status = response.status();
        let body = to_bytes(response.into_body(), 64 * 1024).await.unwrap();
        let value: serde_json::Value = serde_json::from_slice(&body).unwrap();
        if status != StatusCode::OK { panic!("brand save failed: {value}"); }
        assert_eq!(value["data"]["status"], "draft");
        assert_eq!(value["data"]["version"], 1);
        let (status, short): (String, String) = sqlx::query_as(
            "SELECT d.status, d.identity_json::jsonb#>>'{identity,shortName}' \
             FROM brand_identity_drafts d WHERE d.id='brand-draft-brand-http-save-1' AND d.company_id='company'",
        )
        .fetch_one(p.system.holdings[0].raw())
        .await
        .unwrap();
        assert_eq!((status.as_str(), short.as_str()), ("draft", "Acme HTTP"));
        let (audit, outbox): (i64, i64) = sqlx::query_as(
            "SELECT (SELECT count(*)::bigint FROM audit_events WHERE command_id='brand-http-save-1'),\
             (SELECT count(*)::bigint FROM outbox_events WHERE command_id='brand-http-save-1')",
        )
        .fetch_one(p.system.holdings[0].raw())
        .await
        .unwrap();
        assert_eq!((audit, outbox), (1, 1));
        let unpublished_storefront: Option<(String, String)> = sqlx::query_as(
            "SELECT short_name,accent_color FROM storefront_app_brands WHERE company_id='company'",
        )
        .fetch_optional(p.system.holdings[0].raw())
        .await
        .unwrap();
        assert_eq!(
            unpublished_storefront,
            Some(("Branding owned".into(), "#123456".into())),
            "an unpublished HTTP draft leaves the Branding-owned storefront unchanged"
        );
        let before: (i64, i64, i64, i64, i64) = sqlx::query_as(
            "SELECT (SELECT count(*) FROM brand_identity_drafts WHERE company_id='company'),(SELECT count(*) FROM brand_identity_events WHERE company_id='company'),(SELECT count(*) FROM command_receipts WHERE command_id='brand-http-save-1'),(SELECT count(*) FROM audit_events WHERE command_id='brand-http-save-1'),(SELECT count(*) FROM outbox_events WHERE command_id='brand-http-save-1')",
        ).fetch_one(p.system.holdings[0].raw()).await.unwrap();
        assert_eq!(before, (1, 1, 1, 1, 1));
        let snapshot_sql = "SELECT jsonb_build_object('drafts',(SELECT coalesce(jsonb_agg(to_jsonb(d) ORDER BY d.id),'[]'::jsonb) FROM brand_identity_drafts d WHERE d.company_id='company'),'events',(SELECT coalesce(jsonb_agg(to_jsonb(e) ORDER BY e.id),'[]'::jsonb) FROM brand_identity_events e WHERE e.company_id='company'),'receipt',(SELECT coalesce(jsonb_agg(to_jsonb(r) ORDER BY r.command_id),'[]'::jsonb) FROM command_receipts r WHERE r.command_id='brand-http-save-1'),'audit',(SELECT coalesce(jsonb_agg(to_jsonb(a) ORDER BY to_jsonb(a)::text),'[]'::jsonb) FROM audit_events a WHERE a.command_id='brand-http-save-1'),'outbox',(SELECT coalesce(jsonb_agg(to_jsonb(o) ORDER BY to_jsonb(o)::text),'[]'::jsonb) FROM outbox_events o WHERE o.command_id='brand-http-save-1'))::text";
        let snapshot: String = sqlx::query_scalar(snapshot_sql).fetch_one(p.system.holdings[0].raw()).await.unwrap();
        let replay = Request::builder()
            .method("POST").uri("/api/v1/holdings/acme/brand")
            .header("host", "acme.example.test").header("cookie", cookie(&p))
            .header("origin", "https://acme.example.test").header("idempotency-key", "brand-http-save-1")
            .header("x-erpx-context-company", "company").header("x-erpx-context-assignment", "brand-fixture-a")
            .header("x-erpx-context-revision", "7").header("x-erpx-context-assignment-version", "3")
            .header("content-type", "application/json")
            .body(Body::from(r##"{"action":"save","expectedPublishedVersion":0,"identity":{"identity":{"shortName":"Acme HTTP","tagline":"Native brand"},"visual":{"accentColor":"#224488","logoPublicationId":null}},"reason":"Prepare the current storefront identity."}"##)).unwrap();
        let response = app.clone().oneshot(replay).await.unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        let replay_value: serde_json::Value = serde_json::from_slice(&to_bytes(response.into_body(), 64 * 1024).await.unwrap()).unwrap();
        assert_eq!(replay_value["data"], value["data"]);
        let after: (i64, i64, i64, i64, i64) = sqlx::query_as(
            "SELECT (SELECT count(*) FROM brand_identity_drafts WHERE company_id='company'),(SELECT count(*) FROM brand_identity_events WHERE company_id='company'),(SELECT count(*) FROM command_receipts WHERE command_id='brand-http-save-1'),(SELECT count(*) FROM audit_events WHERE command_id='brand-http-save-1'),(SELECT count(*) FROM outbox_events WHERE command_id='brand-http-save-1')",
        ).fetch_one(p.system.holdings[0].raw()).await.unwrap();
        assert_eq!(after, before);
        let after_replay: String = sqlx::query_scalar(snapshot_sql).fetch_one(p.system.holdings[0].raw()).await.unwrap();
        assert_eq!(after_replay, snapshot);
        let conflict = Request::builder()
            .method("POST").uri("/api/v1/holdings/acme/brand")
            .header("host", "acme.example.test").header("cookie", cookie(&p))
            .header("origin", "https://acme.example.test").header("idempotency-key", "brand-http-save-1")
            .header("x-erpx-context-company", "company").header("x-erpx-context-assignment", "brand-fixture-a")
            .header("x-erpx-context-revision", "7").header("x-erpx-context-assignment-version", "3")
            .header("content-type", "application/json")
            .body(Body::from(r##"{"action":"save","expectedPublishedVersion":0,"identity":{"identity":{"shortName":"Changed HTTP","tagline":"Native brand"},"visual":{"accentColor":"#224488","logoPublicationId":null}},"reason":"Prepare the current storefront identity."}"##)).unwrap();
        let response = app.clone().oneshot(conflict).await.unwrap();
        assert_eq!(response.status(), StatusCode::CONFLICT);
        let error: serde_json::Value = serde_json::from_slice(&to_bytes(response.into_body(), 64 * 1024).await.unwrap()).unwrap();
        assert_eq!(error["error"]["code"], "IDEMPOTENCY_CONFLICT");
        let after_conflict: String = sqlx::query_scalar(snapshot_sql).fetch_one(p.system.holdings[0].raw()).await.unwrap();
        assert_eq!(after_conflict, snapshot);
        // A stale selected-work revision must be rejected even for a previously
        // committed key, before a replay can return the retained receipt.
        let stale = Request::builder()
            .method("POST").uri("/api/v1/holdings/acme/brand")
            .header("host", "acme.example.test").header("cookie", cookie(&p))
            .header("origin", "https://acme.example.test").header("idempotency-key", "brand-http-save-1")
            .header("x-erpx-context-company", "company").header("x-erpx-context-assignment", "brand-fixture-a")
            .header("x-erpx-context-revision", "6").header("x-erpx-context-assignment-version", "3")
            .header("content-type", "application/json")
            .body(Body::from(r##"{"action":"save","expectedPublishedVersion":0,"identity":{"identity":{"shortName":"Acme HTTP","tagline":"Native brand"},"visual":{"accentColor":"#224488","logoPublicationId":null}},"reason":"Prepare the current storefront identity."}"##)).unwrap();
        let response = app.clone().oneshot(stale).await.unwrap();
        assert_eq!(response.status(), StatusCode::CONFLICT);
        let error: serde_json::Value = serde_json::from_slice(&to_bytes(response.into_body(), 64 * 1024).await.unwrap()).unwrap();
        assert_eq!(error["error"]["code"], "WORK_CONTEXT_CHANGED");
        let after_stale: String = sqlx::query_scalar(snapshot_sql).fetch_one(p.system.holdings[0].raw()).await.unwrap();
        assert_eq!(after_stale, snapshot);
        let _ = owned_maker(&p);
    })
    .await;
}

#[tokio::test]
async fn brand_http_requires_origin_and_idempotency_and_rejects_foreign_scope() {
    review::account::with_system(|system| async move {
        let p = review::setup_with_finance(system, false).await;
        seed(&p).await;
        let app = router(&p);
        let without_key = Request::builder()
            .method("POST")
            .uri("/api/v1/holdings/acme/brand")
            .header("host", "acme.example.test")
            .header("cookie", cookie(&p))
            .header("origin", "https://acme.example.test")
            .header("x-erpx-context-company", "company")
            .header("x-erpx-context-assignment", "brand-fixture-a")
            .header("x-erpx-context-revision", "7")
            .header("x-erpx-context-assignment-version", "3")
            .header("content-type", "application/json")
            .body(Body::from(r#"{"action":"save"}"#))
            .unwrap();
        assert_eq!(
            app.clone().oneshot(without_key).await.unwrap().status(),
            StatusCode::UNPROCESSABLE_ENTITY
        );
        let foreign_origin = Request::builder()
            .method("POST")
            .uri("/api/v1/holdings/acme/brand")
            .header("host", "acme.example.test")
            .header("cookie", cookie(&p))
            .header("origin", "https://foreign.example.test")
            .header("idempotency-key", "brand-http-origin")
            .header("x-erpx-context-company", "company")
            .header("x-erpx-context-assignment", "brand-fixture-a")
            .header("x-erpx-context-revision", "7")
            .header("x-erpx-context-assignment-version", "3")
            .header("content-type", "application/json")
            .body(Body::from(r#"{"action":"save"}"#))
            .unwrap();
        assert_eq!(
            app.clone().oneshot(foreign_origin).await.unwrap().status(),
            StatusCode::FORBIDDEN
        );
        let unknown_host = Request::builder()
            .method("GET")
            .uri("/api/v1/holdings/acme/brand")
            .header("host", "unknown.example.test")
            .header("cookie", cookie(&p))
            .body(Body::empty())
            .unwrap();
        assert_eq!(
            app.clone().oneshot(unknown_host).await.unwrap().status(),
            StatusCode::NOT_FOUND
        );
    })
    .await;
}

#[tokio::test]
async fn brand_route_is_reachable_through_the_private_api_boundary() {
    review::account::with_system(|system| async move {
        let p = review::setup_with_finance(system, false).await;
        seed(&p).await;
        let mut document = private_fixture::document(&p.system.control, &p.system.holdings).await;
        document["financeJournalReads"] =
            serde_json::json!([{"holdingId": "h001", "companyId": "company"}]);
        let configuration = DevelopmentApiConfiguration::parse(&document.to_string()).unwrap();
        let runtime = assemble_development_api(
            configuration,
            p.system.scenario.clock.clone(),
            Arc::new(SystemAuthenticationSecrets),
        )
        .await
        .unwrap();
        let request = Request::builder()
            .method("GET")
            .uri("/api/v1/holdings/acme/brand")
            .header("host", "acme.example.test")
            .header("cookie", cookie(&p))
            .header("x-erpx-context-company", "company")
            .header("x-erpx-context-assignment", "brand-fixture-a")
            .header("x-erpx-context-revision", "7")
            .header("x-erpx-context-assignment-version", "3")
            .body(Body::empty())
            .unwrap();
        let response = runtime.router().oneshot(request).await.unwrap();
        let status = response.status();
        let body = to_bytes(response.into_body(), 1024 * 1024).await.unwrap();
        runtime.close().await;
        assert_eq!(status, StatusCode::OK, "{}", String::from_utf8_lossy(&body));
        let value: serde_json::Value = serde_json::from_slice(&body).unwrap();
        assert!(value["data"]["drafts"].is_array());
    })
    .await;
}

#[tokio::test]
async fn brand_http_independent_publication_replays_and_rejects_self_review() {
    // The TS policy oracle is retired: native domain/policy.rs is the sole
    // owner of the independent-publication contract (403 /
    // BRAND_INDEPENDENT_PUBLICATION) asserted against the HTTP route below.
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    assert!(!root.join("modules/brand/server/src/domain/policy.ts").exists());
    review::account::with_system(|system| async move {
        let p=review::setup_with_finance(system,false).await;
        seed(&p).await;
        let db=p.system.holdings[0].raw();
        sqlx::query("INSERT INTO storefront_app_brands(company_id,short_name,accent_color,updated_by,updated_at) VALUES('company','Branding owned','#123456','fixture',1)").execute(db).await.unwrap();
        sqlx::raw_sql("INSERT INTO hr_people(id,user_id,company_id,legal_name,country_code,status,version,created_by,created_at,updated_at) VALUES('brand-person-b','fixture-b','company','Synthetic Brand reviewer','TH','active',1,'synthetic-fixture',0,0); INSERT INTO hr_engagements(id,person_id,company_id,worker_type,employment_type,status,start_date,job_title,currency,version,created_by,created_at,updated_at) VALUES('brand-engagement-b','brand-person-b','company','employee','salaried','active','2026-01-01','Brand reviewer','THB',1,'synthetic-fixture',0,0); INSERT INTO iam_members(company_id,user_id,principal_id,person_id,status,login_policy,version) VALUES('company','fixture-b','local:fixture-b','brand-person-b','active','local',1); INSERT INTO assignments(id,user_id,role,modules_json,company_id,valid_from,valid_until,version,scope_kind) VALUES('brand-fixture-b','fixture-b','custom_brand_manager','[\"brand\"]','company',0,9007199254740991,3,'holding'); UPDATE active_work_contexts SET assignment_id='brand-fixture-b',assignment_version=3,revision=7 WHERE user_id='fixture-b'").execute(db).await.unwrap();
        let app=router(&p);
        let request=|token:&str,assignment:&str,key:&str,body:&str| Request::builder()
            .method("POST").uri("/api/v1/holdings/acme/brand").header("host","acme.example.test")
            .header("cookie",format!("__Host-erpx-product={token}"))
            .header("origin","https://acme.example.test").header("idempotency-key",key)
            .header("x-erpx-context-company","company").header("x-erpx-context-assignment",assignment)
            .header("x-erpx-context-revision","7").header("x-erpx-context-assignment-version","3")
            .header("content-type","application/json").body(Body::from(body.to_owned())).unwrap();
        let maker=p.maker_token.expose(); let reviewer=p.reviewer_token.expose();
        let draft=r##"{"action":"save","expectedPublishedVersion":0,"identity":{"identity":{"shortName":"Reviewed HTTP","tagline":"Independent review"},"visual":{"accentColor":"#224488","logoPublicationId":null}},"reason":"Prepare reviewable identity"}"##;
        let response=app.clone().oneshot(request(maker,"brand-fixture-a","brand-http-independent-draft",draft)).await.unwrap(); assert_eq!(response.status(),StatusCode::OK);
        let unpublished_storefront:Option<(String,String)>=sqlx::query_as("SELECT short_name,accent_color FROM storefront_app_brands WHERE company_id='company'").fetch_optional(db).await.unwrap(); assert_eq!(unpublished_storefront,Some(("Branding owned".into(),"#123456".into())),"an unpublished HTTP draft leaves the Branding-owned storefront unchanged");
        let publish=r#"{"action":"publish","id":"brand-draft-brand-http-independent-draft","expectedVersion":1,"expectedPublishedVersion":0,"reason":"Independent publication review"}"#;
        let response=app.clone().oneshot(request(maker,"brand-fixture-a","brand-http-self-publish",publish)).await.unwrap(); assert_eq!(response.status(),StatusCode::FORBIDDEN);
        let error:serde_json::Value=serde_json::from_slice(&to_bytes(response.into_body(),64*1024).await.unwrap()).unwrap(); assert_eq!(error["error"]["code"],"BRAND_INDEPENDENT_PUBLICATION");
        let denied:(i64,i64,i64,i64)=sqlx::query_as("SELECT (SELECT count(*) FROM brand_identity_versions),(SELECT count(*) FROM command_receipts WHERE command_id='brand-http-self-publish'),(SELECT count(*) FROM audit_events WHERE command_id='brand-http-self-publish'),(SELECT count(*) FROM outbox_events WHERE command_id='brand-http-self-publish')").fetch_one(db).await.unwrap(); assert_eq!(denied,(0,0,0,0));
        let response=app.clone().oneshot(request(reviewer,"brand-fixture-b","brand-http-independent-publish",publish)).await.unwrap(); assert_eq!(response.status(),StatusCode::OK);
        let published:serde_json::Value=serde_json::from_slice(&to_bytes(response.into_body(),64*1024).await.unwrap()).unwrap();
        assert_eq!(published["data"]["status"],"published"); assert_eq!(published["data"]["version"],2); assert_eq!(published["data"]["revision"],1);
        let snapshot_sql="SELECT jsonb_build_object('draft',(SELECT to_jsonb(d) FROM brand_identity_drafts d WHERE d.id='brand-draft-brand-http-independent-draft'),'versions',(SELECT coalesce(jsonb_agg(to_jsonb(v) ORDER BY v.id),'[]'::jsonb) FROM brand_identity_versions v WHERE v.company_id='company'),'active',(SELECT to_jsonb(a) FROM brand_identity_active a WHERE a.company_id='company'),'events',(SELECT coalesce(jsonb_agg(to_jsonb(e) ORDER BY e.id),'[]'::jsonb) FROM brand_identity_events e WHERE e.company_id='company'),'receipt',(SELECT to_jsonb(r) FROM command_receipts r WHERE r.command_id='brand-http-independent-publish'),'audit',(SELECT coalesce(jsonb_agg(to_jsonb(a) ORDER BY to_jsonb(a)::text),'[]'::jsonb) FROM audit_events a WHERE a.command_id='brand-http-independent-publish'),'outbox',(SELECT coalesce(jsonb_agg(to_jsonb(o) ORDER BY to_jsonb(o)::text),'[]'::jsonb) FROM outbox_events o WHERE o.command_id='brand-http-independent-publish'))::text";
        let snapshot:String=sqlx::query_scalar(snapshot_sql).fetch_one(db).await.unwrap(); let facts:serde_json::Value=serde_json::from_str(&snapshot).unwrap();
        assert_eq!(facts["draft"]["status"],"published"); assert_eq!(facts["draft"]["version"],2);
        assert_eq!(facts["draft"]["created_by"],"fixture-a");
        assert_eq!(facts["versions"].as_array().unwrap().len(),1);
        assert_eq!(facts["versions"][0]["created_by"],"fixture-a"); assert_eq!(facts["versions"][0]["published_by"],"fixture-b");
        assert_eq!(facts["versions"][0]["draft_id"],"brand-draft-brand-http-independent-draft");
        assert_eq!(facts["active"]["identity_version_id"],facts["versions"][0]["id"]);
        assert_eq!(facts["active"]["version"],1); assert_eq!(facts["active"]["updated_by"],"fixture-b");
        let identity:serde_json::Value=serde_json::from_str(facts["versions"][0]["identity_json"].as_str().unwrap()).unwrap();
        assert_eq!(identity["identity"]["shortName"],"Reviewed HTTP"); assert_eq!(identity["visual"]["accentColor"],"#224488");
        let published_storefront:(String,String)=sqlx::query_as("SELECT short_name,accent_color FROM storefront_app_brands WHERE company_id='company'").fetch_one(db).await.unwrap(); assert_eq!(published_storefront,("Branding owned".into(),"#123456".into()),"identity publication never overwrites the Branding-owned storefront row");
        assert_eq!(facts["events"].as_array().unwrap().len(),2); assert!(facts["receipt"].is_object()); assert_eq!(facts["audit"].as_array().unwrap().len(),1); assert_eq!(facts["outbox"].as_array().unwrap().len(),1);
        let response=app.clone().oneshot(request(reviewer,"brand-fixture-b","brand-http-independent-publish",publish)).await.unwrap(); assert_eq!(response.status(),StatusCode::OK);
        let replay:serde_json::Value=serde_json::from_slice(&to_bytes(response.into_body(),64*1024).await.unwrap()).unwrap(); assert_eq!(replay["data"],published["data"]);
        let after:String=sqlx::query_scalar(snapshot_sql).fetch_one(db).await.unwrap(); assert_eq!(after,snapshot);
        let stale=r#"{"action":"publish","id":"brand-draft-brand-http-independent-draft","expectedVersion":1,"expectedPublishedVersion":0,"reason":"Stale independent publication"}"#;
        let response=app.clone().oneshot(request(reviewer,"brand-fixture-b","brand-http-stale-publish",stale)).await.unwrap(); assert_eq!(response.status(),StatusCode::NOT_FOUND);
        let error:serde_json::Value=serde_json::from_slice(&to_bytes(response.into_body(),64*1024).await.unwrap()).unwrap(); assert_eq!(error["error"]["code"],"BRAND_DRAFT_UNAVAILABLE");
        let after_stale:String=sqlx::query_scalar(snapshot_sql).fetch_one(db).await.unwrap(); assert_eq!(after_stale,snapshot);
        let stale_effects:(i64,i64,i64)=sqlx::query_as("SELECT (SELECT count(*) FROM command_receipts WHERE command_id='brand-http-stale-publish'),(SELECT count(*) FROM audit_events WHERE command_id='brand-http-stale-publish'),(SELECT count(*) FROM outbox_events WHERE command_id='brand-http-stale-publish')").fetch_one(db).await.unwrap(); assert_eq!(stale_effects,(0,0,0));
    }).await;
}
