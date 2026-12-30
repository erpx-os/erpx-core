//! Composed native Marketing lead/asset HTTP over the real Account session,
//! current IAM, same-unit Commercial History and PostgreSQL.
#![allow(dead_code)]
#[path = "../../support/finance/review-composition.rs"]
mod review;
use axum::{
    body::{Body, to_bytes},
    http::{Request, StatusCode},
};
use erpx_marketing_server::public::lead_candidate_command_http::{
    MarketingLeadCommandHttpTarget, marketing_lead_command_http_router,
};
use erpx_marketing_server::public::lead_candidate_http::{
    MarketingLeadHttpTarget, marketing_lead_http_router,
};
use erpx_marketing_server::public::marketing_route_command_http::{
    MarketingRouteCommandHttpTarget, marketing_route_command_http_router,
};
use erpx_platform_composition::field_service_reservation_read_http::FieldServiceReadScopeHeaders;
use erpx_platform_composition::marketing::{
    MarketingBackend, MarketingConfiguration, MarketingService,
};
use erpx_platform_shared_server::public::Clock;
use std::collections::BTreeSet;
use std::sync::Arc;
use tower::ServiceExt;

fn cookie(p: &review::Prepared) -> String {
    format!("__Host-erpx-product={}", p.maker_token.expose())
}

fn request(path: &str, p: &review::Prepared) -> Request<Body> {
    request_for(path, p, "company", "finance-fixture-a")
}

fn request_for(
    path: &str,
    p: &review::Prepared,
    company: &str,
    assignment: &str,
) -> Request<Body> {
    Request::builder()
        .method("GET")
        .uri(path)
        .header("host", "acme.example.test")
        .header("cookie", cookie(p))
        .header("x-erpx-context-company", company)
        .header("x-erpx-context-assignment", assignment)
        .header("x-erpx-context-revision", "7")
        .header("x-erpx-context-assignment-version", "4")
        .body(Body::empty())
        .unwrap()
}

async fn json(response: axum::response::Response) -> serde_json::Value {
    let bytes = to_bytes(response.into_body(), 1024 * 1024).await.unwrap();
    serde_json::from_slice(&bytes).unwrap_or(serde_json::Value::Null)
}

async fn get(
    app: &axum::Router,
    path: &str,
    p: &review::Prepared,
) -> (StatusCode, serde_json::Value) {
    get_for(app, path, p, "company", "finance-fixture-a").await
}

async fn get_for(
    app: &axum::Router,
    path: &str,
    p: &review::Prepared,
    company: &str,
    assignment: &str,
) -> (StatusCode, serde_json::Value) {
    let response = app
        .clone()
        .oneshot(request_for(path, p, company, assignment))
        .await
        .unwrap();
    let status = response.status();
    (status, json(response).await)
}

fn command_request(
    path: &str,
    p: &review::Prepared,
    key: &str,
    body: serde_json::Value,
) -> Request<Body> {
    command_request_for(path, p, key, body, "company", "finance-fixture-a")
}

fn command_request_for(
    path: &str,
    p: &review::Prepared,
    key: &str,
    body: serde_json::Value,
    company: &str,
    assignment: &str,
) -> Request<Body> {
    Request::builder()
        .method("POST")
        .uri(path)
        .header("host", "acme.example.test")
        .header("origin", "https://acme.example.test")
        .header("cookie", cookie(p))
        .header("content-type", "application/json")
        .header("idempotency-key", key)
        .header("x-erpx-context-company", company)
        .header("x-erpx-context-assignment", assignment)
        .header("x-erpx-context-revision", "7")
        .header("x-erpx-context-assignment-version", "4")
        .body(Body::from(body.to_string()))
        .unwrap()
}

fn assert_denied(status: StatusCode, body: &serde_json::Value) {
    assert!(status.is_client_error(), "{status}: {body}");
    assert!(body.get("data").is_none(), "{body}");
}

fn engagement(expected_version: i64) -> serde_json::Value {
    serde_json::json!({
        "action": "record-engagement",
        "expectedVersion": expected_version,
        "reason": "Reviewed the lead and recorded the current engagement.",
        "eventType": "email_open",
        "channel": "email"
    })
}

/// Candidate capture requires the selected branch workspace, so the native
/// command carries the exact branch slug header.
fn branch_command_request(
    path: &str,
    p: &review::Prepared,
    key: &str,
    body: serde_json::Value,
) -> Request<Body> {
    let mut request = command_request(path, p, key, body);
    request
        .headers_mut()
        .insert("x-erpx-workspace-branch", "north".parse().unwrap());
    request
}

async fn effects(p: &review::Prepared, key: &str) -> (i64, i64, i64) {
    sqlx::query_as(
        "SELECT (SELECT count(*) FROM command_receipts WHERE command_id=$1),\
         (SELECT count(*) FROM audit_events WHERE command_id=$1),\
         (SELECT count(*) FROM outbox_events WHERE command_id=$1)",
    )
    .bind(key)
    .fetch_one(p.system.holdings[0].raw())
    .await
    .unwrap()
}

async fn grant_marketing(p: &review::Prepared) {
    sqlx::raw_sql(
        "INSERT INTO iam_role_revisions(company_id,role_id,revision,permissions_json,grantable_json,scopes_json,created_by,created_at) \
         VALUES('*','custom_finance_review',2,'[\"finance.read\",\"records.read\",\"records.write\",\"module.marketing.read\"]','[]','[\"holding\"]','fixture',0);\
         UPDATE iam_roles SET published_revision=2 WHERE company_id='*' AND id='custom_finance_review';\
         UPDATE assignments SET modules_json='[\"finance\",\"marketing\"]',version=4 WHERE id='finance-fixture-a';\
         UPDATE active_work_contexts SET assignment_version=4 WHERE assignment_id='finance-fixture-a'",
    )
    .execute(p.system.holdings[0].raw())
    .await
    .unwrap();
    let now = p.system.scenario.clock.now().get();
    let expires = now + 3_600_000;
    sqlx::raw_sql(sqlx::AssertSqlSafe(format!(
        "INSERT INTO company_package_grants(company_id,package_id,package_version,state,starts_at,ends_at,version,reason,evidence,updated_at) \
         VALUES('company','sales-marketing',1,'active',0,{expires},1,'Synthetic reviewed marketing purchase','public synthetic evidence',{now}),\
               ('company','sales',1,'active',0,{expires},1,'Synthetic reviewed sales dependency','public synthetic evidence',{now}),\
               ('company','inventory',1,'active',0,{expires},1,'Synthetic reviewed inventory dependency','public synthetic evidence',{now}),\
               ('company','finance',1,'active',0,{expires},1,'Synthetic reviewed finance dependency','public synthetic evidence',{now});\
         INSERT INTO company_package_grant_events(id,company_id,package_id,actor_id,request_hash,before_json,after_json,created_at) \
         SELECT 'marketing-grant-'||package_id,company_id,package_id,'fixture-a','synthetic-request',NULL,jsonb_build_object('companyId',company_id,'packageId',package_id,'packageVersion',package_version,'state',state,'startsAt',starts_at,'endsAt',ends_at,'version',version,'reason',reason,'evidence',evidence),{now} \
         FROM company_package_grants WHERE company_id='company' AND package_id IN ('sales-marketing','sales','inventory','finance')"
    )))
    .execute(p.system.holdings[0].raw())
    .await
    .unwrap();
}

async fn grant_marketing_iam_only(p: &review::Prepared) {
    sqlx::raw_sql(
        "INSERT INTO iam_role_revisions(company_id,role_id,revision,permissions_json,grantable_json,scopes_json,created_by,created_at) \
         VALUES('*','custom_finance_review',2,'[\"finance.read\",\"records.read\",\"records.write\",\"module.marketing.read\"]','[]','[\"holding\"]','fixture',0);\
         UPDATE iam_roles SET published_revision=2 WHERE company_id='*' AND id='custom_finance_review';\
         UPDATE assignments SET modules_json='[\"finance\",\"marketing\"]',version=4 WHERE id='finance-fixture-a';\
         UPDATE active_work_contexts SET assignment_version=4 WHERE assignment_id='finance-fixture-a'",
    )
    .execute(p.system.holdings[0].raw())
    .await
    .unwrap();
}

async fn grant_marketing_without_finance_read(p: &review::Prepared) {
    sqlx::raw_sql(
        "INSERT INTO iam_role_revisions(company_id,role_id,revision,permissions_json,grantable_json,scopes_json,created_by,created_at) \
         VALUES('*','custom_finance_review',2,'[\"records.read\",\"records.write\",\"module.marketing.read\"]','[]','[\"holding\"]','fixture',0);\
         UPDATE iam_roles SET published_revision=2 WHERE company_id='*' AND id='custom_finance_review';\
         UPDATE assignments SET modules_json='[\"finance\",\"marketing\"]',version=4 WHERE id='finance-fixture-a';\
         UPDATE active_work_contexts SET assignment_version=4 WHERE assignment_id='finance-fixture-a'",
    )
    .execute(p.system.holdings[0].raw())
    .await
    .unwrap();
    let now = p.system.scenario.clock.now().get();
    let expires = now + 3_600_000;
    sqlx::raw_sql(sqlx::AssertSqlSafe(format!(
        "INSERT INTO company_package_grants(company_id,package_id,package_version,state,starts_at,ends_at,version,reason,evidence,updated_at) \
         VALUES('company','sales-marketing',1,'active',0,{expires},1,'Synthetic reviewed marketing purchase','public synthetic evidence',{now}),\
               ('company','sales',1,'active',0,{expires},1,'Synthetic reviewed sales dependency','public synthetic evidence',{now}),\
               ('company','inventory',1,'active',0,{expires},1,'Synthetic reviewed inventory dependency','public synthetic evidence',{now}),\
               ('company','finance',1,'active',0,{expires},1,'Synthetic reviewed finance dependency','public synthetic evidence',{now});\
         INSERT INTO company_package_grant_events(id,company_id,package_id,actor_id,request_hash,before_json,after_json,created_at) \
         SELECT 'marketing-grant-'||package_id,company_id,package_id,'fixture-a','synthetic-request',NULL,jsonb_build_object('companyId',company_id,'packageId',package_id,'packageVersion',package_version,'state',state,'startsAt',starts_at,'endsAt',ends_at,'version',version,'reason',reason,'evidence',evidence),{now} \
         FROM company_package_grants WHERE company_id='company' AND package_id IN ('sales-marketing','sales','inventory','finance')"
    )))
    .execute(p.system.holdings[0].raw())
    .await
    .unwrap();
}

async fn grant_marketing_without_records_write(p: &review::Prepared) {
    sqlx::raw_sql(
        "INSERT INTO iam_role_revisions(company_id,role_id,revision,permissions_json,grantable_json,scopes_json,created_by,created_at) \
         VALUES('*','custom_finance_review',2,'[\"finance.read\",\"records.read\",\"module.marketing.read\"]','[]','[\"holding\"]','fixture',0);\
         UPDATE iam_roles SET published_revision=2 WHERE company_id='*' AND id='custom_finance_review';\
         UPDATE assignments SET modules_json='[\"finance\",\"marketing\"]',version=4 WHERE id='finance-fixture-a';\
         UPDATE active_work_contexts SET assignment_version=4 WHERE assignment_id='finance-fixture-a'",
    )
    .execute(p.system.holdings[0].raw())
    .await
    .unwrap();
    let now = p.system.scenario.clock.now().get();
    let expires = now + 3_600_000;
    sqlx::raw_sql(sqlx::AssertSqlSafe(format!(
        "INSERT INTO company_package_grants(company_id,package_id,package_version,state,starts_at,ends_at,version,reason,evidence,updated_at) \
         VALUES('company','sales-marketing',1,'active',0,{expires},1,'Synthetic reviewed marketing purchase','public synthetic evidence',{now}),\
               ('company','sales',1,'active',0,{expires},1,'Synthetic reviewed sales dependency','public synthetic evidence',{now}),\
               ('company','inventory',1,'active',0,{expires},1,'Synthetic reviewed inventory dependency','public synthetic evidence',{now}),\
               ('company','finance',1,'active',0,{expires},1,'Synthetic reviewed finance dependency','public synthetic evidence',{now});\
         INSERT INTO company_package_grant_events(id,company_id,package_id,actor_id,request_hash,before_json,after_json,created_at) \
         SELECT 'marketing-grant-'||package_id,company_id,package_id,'fixture-a','synthetic-request',NULL,jsonb_build_object('companyId',company_id,'packageId',package_id,'packageVersion',package_version,'state',state,'startsAt',starts_at,'endsAt',ends_at,'version',version,'reason',reason,'evidence',evidence),{now} \
         FROM company_package_grants WHERE company_id='company' AND package_id IN ('sales-marketing','sales','inventory','finance')"
    )))
    .execute(p.system.holdings[0].raw())
    .await
    .unwrap();
}

async fn grant_marketing_without_module(p: &review::Prepared) {
    sqlx::raw_sql(
        "INSERT INTO iam_role_revisions(company_id,role_id,revision,permissions_json,grantable_json,scopes_json,created_by,created_at) \
         VALUES('*','custom_finance_review',2,'[\"finance.read\",\"records.read\",\"records.write\"]','[]','[\"holding\"]','fixture',0);\
         UPDATE iam_roles SET published_revision=2 WHERE company_id='*' AND id='custom_finance_review';\
         UPDATE assignments SET modules_json='[\"finance\"]',version=4 WHERE id='finance-fixture-a';\
         UPDATE active_work_contexts SET assignment_version=4 WHERE assignment_id='finance-fixture-a'",
    )
    .execute(p.system.holdings[0].raw())
    .await
    .unwrap();
    let now = p.system.scenario.clock.now().get();
    let expires = now + 3_600_000;
    sqlx::raw_sql(sqlx::AssertSqlSafe(format!(
        "INSERT INTO company_package_grants(company_id,package_id,package_version,state,starts_at,ends_at,version,reason,evidence,updated_at) \
         VALUES('company','sales-marketing',1,'active',0,{expires},1,'Synthetic reviewed marketing purchase','public synthetic evidence',{now}),\
               ('company','sales',1,'active',0,{expires},1,'Synthetic reviewed sales dependency','public synthetic evidence',{now}),\
               ('company','inventory',1,'active',0,{expires},1,'Synthetic reviewed inventory dependency','public synthetic evidence',{now}),\
               ('company','finance',1,'active',0,{expires},1,'Synthetic reviewed finance dependency','public synthetic evidence',{now});\
         INSERT INTO company_package_grant_events(id,company_id,package_id,actor_id,request_hash,before_json,after_json,created_at) \
         SELECT 'marketing-grant-'||package_id,company_id,package_id,'fixture-a','synthetic-request',NULL,jsonb_build_object('companyId',company_id,'packageId',package_id,'packageVersion',package_version,'state',state,'startsAt',starts_at,'endsAt',ends_at,'version',version,'reason',reason,'evidence',evidence),{now} \
         FROM company_package_grants WHERE company_id='company' AND package_id IN ('sales-marketing','sales','inventory','finance')"
    )))
    .execute(p.system.holdings[0].raw())
    .await
    .unwrap();
}

async fn grant_second_company(p: &review::Prepared) {
    sqlx::raw_sql(
        "INSERT INTO assignments(id,user_id,role,modules_json,company_id,valid_from,valid_until,version,scope_kind) \
         SELECT 'finance-fixture-a-company2',user_id,role,modules_json,'company2',valid_from,valid_until,version,scope_kind \
         FROM assignments WHERE id='finance-fixture-a';\
         INSERT INTO active_work_contexts(session_id,user_id,company_id,assignment_id,assignment_version,revision,expires_at,updated_at) \
         SELECT session_id,user_id,'company2','finance-fixture-a-company2',assignment_version,revision,expires_at,updated_at \
         FROM active_work_contexts WHERE user_id='fixture-a' AND company_id='company' AND assignment_id='finance-fixture-a'",
    )
    .execute(p.system.holdings[0].raw())
    .await
    .unwrap();
    let now = p.system.scenario.clock.now().get();
    let expires = now + 3_600_000;
    sqlx::raw_sql(sqlx::AssertSqlSafe(format!(
        "INSERT INTO company_package_grants(company_id,package_id,package_version,state,starts_at,ends_at,version,reason,evidence,updated_at) \
         VALUES('company2','sales-marketing',1,'active',0,{expires},1,'Synthetic reviewed marketing purchase','public synthetic evidence',{now}),\
               ('company2','sales',1,'active',0,{expires},1,'Synthetic reviewed sales dependency','public synthetic evidence',{now}),\
               ('company2','inventory',1,'active',0,{expires},1,'Synthetic reviewed inventory dependency','public synthetic evidence',{now}),\
               ('company2','finance',1,'active',0,{expires},1,'Synthetic reviewed finance dependency','public synthetic evidence',{now});\
         INSERT INTO company_package_grant_events(id,company_id,package_id,actor_id,request_hash,before_json,after_json,created_at) \
         SELECT 'marketing-grant2-'||package_id,company_id,package_id,'fixture-a','synthetic-request',NULL,jsonb_build_object('companyId',company_id,'packageId',package_id,'packageVersion',package_version,'state',state,'startsAt',starts_at,'endsAt',ends_at,'version',version,'reason',reason,'evidence',evidence),{now} \
         FROM company_package_grants WHERE company_id='company2' AND package_id IN ('sales-marketing','sales','inventory','finance')"
    )))
    .execute(p.system.holdings[0].raw())
    .await
    .unwrap();
}

async fn seed_second_company_marketing(p: &review::Prepared) {
    sqlx::raw_sql(
        "INSERT INTO organization_nodes(id,kind,slug,display_name,parent_id,company_id,branch_id,status) \
         VALUES('company2','company','acme-second','Synthetic Acme Second',NULL,'company2',NULL,'active') ON CONFLICT DO NOTHING;\
         INSERT INTO marketing_assets(id,company_id,kind,name,configuration_json,preview_json,status,created_by,reviewed_by,version,created_at,updated_at) \
         VALUES('form-company-2','company2','form','Second lead form','{\"consentRequired\":true}','{}','active','fixture-a','fixture-b',1,10,10),\
               ('form-other','other-company','form','Other lead form','{\"consentRequired\":true}','{}','active','fixture-a','fixture-b',1,10,10) ON CONFLICT DO NOTHING;\
         INSERT INTO marketing_asset_events(id,asset_id,version,action,actor_id,reason,status,created_at) \
         VALUES('activation-company-2','form-company-2',1,'activate','fixture-b','approved','active',10),\
               ('activation-other','form-other',1,'activate','fixture-b','approved','active',10) ON CONFLICT DO NOTHING;\
         INSERT INTO marketing_campaigns(id,company_id,code,name,created_by,created_at) \
         VALUES('campaign-autumn-2','company2','AUTUMN2','Second demand','fixture-a',10) ON CONFLICT DO NOTHING;\
         INSERT INTO marketing_lead_candidates(id,company_id,branch_id,department_id,form_id,form_version,contact_name,contact_detail,consent_evidence,attribution_json,brief,status,crm_lead_id,created_by,reviewed_by,version,created_at,updated_at) \
         VALUES('candidate-2','company2','branch',NULL,'form-company-2',1,'Synthetic second','Synthetic channel','Synthetic consent','{\"campaign\":\"AUTUMN2\",\"source\":\"web\"}','Synthetic brief','pending',NULL,'fixture-a',NULL,1,100,100),\
               ('candidate-other','other-company','branch',NULL,'form-other',1,'Synthetic other','Synthetic channel','Synthetic consent','{\"campaign\":\"AUTUMN\",\"source\":\"web\"}','Synthetic brief','pending',NULL,'fixture-a',NULL,1,100,100) ON CONFLICT DO NOTHING;\
         INSERT INTO marketing_engagement_events(id,candidate_id,version,event_type,channel,evidence,actor_id,created_at) \
         VALUES('submission-2','candidate-2',1,'form_submit','web','evidence','fixture-a',100),\
               ('submission-other','candidate-other',1,'form_submit','web','evidence','fixture-a',100) ON CONFLICT DO NOTHING",
    )
    .execute(p.system.holdings[0].raw())
    .await
    .unwrap();
}

async fn seed_marketing(p: &review::Prepared) {
    // The captured activation row is the read-side form binding: bound
    // candidate reads require an `activate` event at the captured version
    // recorded `active`, independently reviewed (`fixture-b` <> creator).
    sqlx::raw_sql(
        "INSERT INTO organization_nodes(id,kind,slug,display_name,parent_id,company_id,branch_id,status) \
         VALUES('branch','branch','north','North','company','company','branch','active') ON CONFLICT DO NOTHING;\
         INSERT INTO marketing_assets(id,company_id,kind,name,configuration_json,preview_json,status,created_by,reviewed_by,version,created_at,updated_at) \
         VALUES('form-company','company','form','Lead form','{\"consentRequired\":true}','{}','active','fixture-a','fixture-b',1,10,10) ON CONFLICT DO NOTHING;\
         INSERT INTO marketing_asset_events(id,asset_id,version,action,actor_id,reason,status,created_at) \
         VALUES('activation-company','form-company',1,'activate','fixture-b','approved','active',10) ON CONFLICT DO NOTHING;\
         INSERT INTO marketing_campaigns(id,company_id,code,name,created_by,created_at) \
         VALUES('campaign-autumn','company','AUTUMN','Autumn demand','fixture-a',10) ON CONFLICT DO NOTHING;\
         INSERT INTO marketing_lead_candidates(id,company_id,branch_id,department_id,form_id,form_version,contact_name,contact_detail,consent_evidence,attribution_json,brief,status,crm_lead_id,created_by,reviewed_by,version,created_at,updated_at) \
         VALUES('candidate-1','company','branch',NULL,'form-company',1,'Synthetic one','Synthetic channel','Synthetic consent','{\"campaign\":\"AUTUMN\",\"source\":\"web\"}','Synthetic brief','pending',NULL,'fixture-a',NULL,1,100,100) ON CONFLICT DO NOTHING;\
         INSERT INTO marketing_engagement_events(id,candidate_id,version,event_type,channel,evidence,actor_id,created_at) \
         VALUES('submission-1','candidate-1',1,'form_submit','web','evidence','fixture-a',100) ON CONFLICT DO NOTHING",
    )
    .execute(p.system.holdings[0].raw())
    .await
    .unwrap();
}

/// Draft assets used by the review transition. `content-review` belongs to a
/// different author so the current session can activate it independently;
/// `content-own` proves the creator cannot independently activate their own
/// draft.
async fn seed_marketing_review_assets(p: &review::Prepared) {
    sqlx::raw_sql(
        "INSERT INTO marketing_assets(id,company_id,kind,name,configuration_json,preview_json,status,created_by,reviewed_by,version,created_at,updated_at) \
         VALUES('content-review','company','content','Reviewable content','{\"reference\":\"Launch brief\"}','{\"summary\":\"Review summary\"}','draft','fixture-b',NULL,1,10,10),\
               ('content-own','company','content','Own content','{\"reference\":\"Own brief\"}','{\"summary\":\"Own summary\"}','draft','fixture-a',NULL,1,10,10) ON CONFLICT DO NOTHING",
    )
    .execute(p.system.holdings[0].raw())
    .await
    .unwrap();
}

fn single_company_configuration() -> MarketingConfiguration {
    MarketingConfiguration::new(
        erpx_platform_shared_server::public::HoldingId::new("h001").unwrap(),
        erpx_platform_shared_server::public::CompanyId::new("company").unwrap(),
    )
}

fn multi_company_configuration() -> MarketingConfiguration {
    MarketingConfiguration::with_companies(
        erpx_platform_shared_server::public::HoldingId::new("h001").unwrap(),
        BTreeSet::from([
            erpx_platform_shared_server::public::CompanyId::new("company").unwrap(),
            erpx_platform_shared_server::public::CompanyId::new("company2").unwrap(),
        ]),
    )
}

fn router(p: &review::Prepared) -> axum::Router {
    lead_router(p, single_company_configuration())
}

fn lead_router(p: &review::Prepared, configuration: MarketingConfiguration) -> axum::Router {
    let service = MarketingService::new(
        p.authorizer.clone(),
        configuration,
        p.system.scenario.clock.clone(),
    );
    let backend = MarketingBackend::new(
        Arc::new(review::account::fixture::account::policy()),
        Arc::new(FieldServiceReadScopeHeaders),
        Arc::new(service),
    );
    marketing_lead_http_router(vec![MarketingLeadHttpTarget {
        host: "acme.example.test".into(),
        holding_slug: "acme".into(),
        origin: "https://acme.example.test".into(),
        backend: Arc::new(backend),
    }])
    .unwrap()
}

fn command_router(p: &review::Prepared) -> axum::Router {
    lead_command_router(p, single_company_configuration())
}

fn lead_command_router(
    p: &review::Prepared,
    configuration: MarketingConfiguration,
) -> axum::Router {
    let service = MarketingService::new(
        p.authorizer.clone(),
        configuration,
        p.system.scenario.clock.clone(),
    );
    let backend = MarketingBackend::new(
        Arc::new(review::account::fixture::account::policy()),
        Arc::new(FieldServiceReadScopeHeaders),
        Arc::new(service),
    );
    marketing_lead_command_http_router(vec![MarketingLeadCommandHttpTarget {
        host: "acme.example.test".into(),
        holding_slug: "acme".into(),
        origin: "https://acme.example.test".into(),
        backend: Arc::new(backend),
    }])
    .unwrap()
}

#[tokio::test]
async fn marketing_lead_http_reads_assets_and_detail_with_same_unit_purchase_history() {
    review::account::with_system(|system| async move {
        let p = review::setup_with_finance(system, false).await;
        grant_marketing(&p).await;
        seed_marketing(&p).await;
        let app = router(&p);

        let assets = app
            .clone()
            .oneshot(request("/api/v1/holdings/acme/marketing/assets", &p))
            .await
            .unwrap();
        assert_eq!(assets.status(), StatusCode::OK);
        let assets = json(assets).await;
        assert_eq!(assets["data"]["assets"].as_array().unwrap().len(), 1);
        assert_eq!(assets["data"]["assets"][0]["id"], "form-company");

        let detail = app
            .clone()
            .oneshot(request(
                "/api/v1/holdings/acme/marketing/leads/candidate-1",
                &p,
            ))
            .await
            .unwrap();
        assert_eq!(detail.status(), StatusCode::OK);
        let detail = json(detail).await;
        assert_eq!(detail["data"]["candidate"]["id"], "candidate-1");
        assert_eq!(detail["data"]["history"].as_array().unwrap().len(), 1);
        let mode = std::env::var("ERPX_COMMERCE_PACKAGE_ENFORCEMENT").unwrap_or_default();
        if mode == "disabled" || mode.is_empty() {
            // Disabled wire: exactly {candidate,history}, no control keys.
            assert!(detail["data"].get("purchase").is_none(), "{detail}");
            assert!(detail["data"].get("canWrite").is_none(), "{detail}");
            assert!(detail["data"].get("canHandoff").is_none(), "{detail}");
            assert!(detail["data"].get("handoffPurchase").is_none(), "{detail}");
        } else {
            assert_eq!(detail["data"]["purchase"]["history"], true);
            assert!(
                !detail["data"]["purchase"]["revision"]
                    .as_str()
                    .unwrap()
                    .is_empty()
            );
            assert!(detail["data"]["canWrite"].is_boolean(), "{detail}");
            assert!(detail["data"]["canHandoff"].is_boolean(), "{detail}");
            assert!(
                !detail["data"]["handoffPurchase"]["revision"]
                    .as_str()
                    .unwrap_or_default()
                    .is_empty(),
                "{detail}"
            );
        }
    })
    .await;
}

#[tokio::test]
async fn marketing_lead_http_denies_without_a_current_purchase_history() {
    review::account::with_system(|system| async move {
        let p = review::setup_with_finance(system, false).await;
        grant_marketing_iam_only(&p).await;
        seed_marketing(&p).await;
        let app = router(&p);
        let denied = app
            .oneshot(request("/api/v1/holdings/acme/marketing/assets", &p))
            .await
            .unwrap();
        let status = denied.status();
        let denied = json(denied).await;
        let mode = std::env::var("ERPX_COMMERCE_PACKAGE_ENFORCEMENT").unwrap_or_default();
        if mode == "enforced" {
            assert_eq!(status, StatusCode::FORBIDDEN, "{denied}");
            assert_eq!(denied["error"]["code"], "PACKAGE_REQUIRED", "{denied}");
        } else {
            // Disabled skips the gate; shadow permits every flag.
            assert_eq!(status, StatusCode::OK, "{denied}");
        }
    })
    .await;
}

#[tokio::test]
async fn marketing_lead_command_records_versioned_engagement_history_and_replays() {
    review::account::with_system(|system| async move {
        let p = review::setup_with_finance(system, false).await;
        grant_marketing(&p).await;
        seed_marketing(&p).await;
        let app = command_router(&p);
        let path = "/api/v1/holdings/acme/marketing/leads/candidate-1/changes";

        let response = app
            .clone()
            .oneshot(command_request(
                path,
                &p,
                "engagement-browser",
                engagement(1),
            ))
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        let response = json(response).await;
        assert_eq!(response["data"]["id"], "candidate-1");
        assert_eq!(response["data"]["status"], "pending");
        assert_eq!(response["data"]["version"], 2);

        let row: (i64, String) = sqlx::query_as(
            "SELECT version,status FROM marketing_lead_candidates WHERE id='candidate-1'",
        )
        .fetch_one(p.system.holdings[0].raw())
        .await
        .unwrap();
        assert_eq!(row, (2, "pending".into()));
        let history: Vec<(i64, String, String, String)> = sqlx::query_as(
            "SELECT version,event_type,channel,evidence FROM marketing_engagement_events \
             WHERE candidate_id='candidate-1' ORDER BY version,id",
        )
        .fetch_all(p.system.holdings[0].raw())
        .await
        .unwrap();
        assert_eq!(history.len(), 2);
        assert_eq!(
            history[1],
            (
                2,
                "email_open".into(),
                "email".into(),
                "Reviewed the lead and recorded the current engagement.".into()
            )
        );
        let evidence: (i64, i64, i64) = sqlx::query_as(
            "SELECT (SELECT count(*) FROM command_receipts WHERE command_id='engagement-browser'),\
             (SELECT count(*) FROM audit_events WHERE command_id='engagement-browser'),\
             (SELECT count(*) FROM outbox_events WHERE command_id='engagement-browser')",
        )
        .fetch_one(p.system.holdings[0].raw())
        .await
        .unwrap();
        assert_eq!(evidence, (1, 1, 1));

        let replay = app
            .clone()
            .oneshot(command_request(
                path,
                &p,
                "engagement-browser",
                engagement(1),
            ))
            .await
            .unwrap();
        assert_eq!(replay.status(), StatusCode::OK);
        assert_eq!(json(replay).await["data"]["version"], 2);
        let after_replay: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM marketing_engagement_events WHERE candidate_id='candidate-1'",
        )
        .fetch_one(p.system.holdings[0].raw())
        .await
        .unwrap();
        assert_eq!(after_replay, 2);

        let stale = app
            .clone()
            .oneshot(command_request(path, &p, "engagement-stale", engagement(1)))
            .await
            .unwrap();
        let status = stale.status();
        let stale = json(stale).await;
        assert_eq!(status, StatusCode::CONFLICT, "{stale}");
        assert_eq!(stale["error"]["code"], "MARKETING_CANDIDATE_CHANGED");
        assert_eq!(
            sqlx::query_scalar::<_, i64>(
                "SELECT count(*) FROM marketing_engagement_events WHERE candidate_id='candidate-1'",
            )
            .fetch_one(p.system.holdings[0].raw())
            .await
            .unwrap(),
            2
        );
    })
    .await;
}

#[tokio::test]
async fn marketing_lead_command_denies_without_purchase_and_non_native_actions() {
    review::account::with_system(|system| async move {
        let p = review::setup_with_finance(system, false).await;
        grant_marketing_iam_only(&p).await;
        seed_marketing(&p).await;
        let app = command_router(&p);
        let path = "/api/v1/holdings/acme/marketing/leads/candidate-1/changes";

        let denied = app
            .clone()
            .oneshot(command_request(path, &p, "engagement-no-purchase", engagement(1)))
            .await
            .unwrap();
        let status = denied.status();
        let denied = json(denied).await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{denied}");
        assert!(
            ["PURCHASE_REQUIRED", "DEPENDENCY_REQUIRED", "PACKAGE_REQUIRED"]
                .contains(&denied["error"]["code"].as_str().unwrap_or(""))
        );

        // New-work creates are denied for the same missing purchase before any
        // Marketing row is written.
        let create = app
            .clone()
            .oneshot(command_request(
                "/api/v1/holdings/acme/marketing/campaigns",
                &p,
                "campaign-no-purchase",
                serde_json::json!({"code": "DENIED", "name": "Denied demand"}),
            ))
            .await
            .unwrap();
        let status = create.status();
        let create = json(create).await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{create}");
        assert!(
            ["PURCHASE_REQUIRED", "DEPENDENCY_REQUIRED", "PACKAGE_REQUIRED"]
                .contains(&create["error"]["code"].as_str().unwrap_or(""))
        );
        assert_eq!(
            sqlx::query_scalar::<_, i64>(
                "SELECT count(*) FROM marketing_campaigns WHERE company_id='company' AND code='DENIED'",
            )
            .fetch_one(p.system.holdings[0].raw())
            .await
            .unwrap(),
            0
        );

        let handoff = app
            .oneshot(command_request(
                path,
                &p,
                "handoff-not-native",
                serde_json::json!({
                    "action": "handoff",
                    "expectedVersion": 1,
                    "reason": "Not part of the native engagement slice.",
                    "dueDate": "2026-12-01"
                }),
            ))
            .await
            .unwrap();
        assert_eq!(handoff.status(), StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(
            json(handoff).await["error"]["code"],
            "MARKETING_COMMAND_NOT_NATIVE"
        );
    })
    .await;
}

#[tokio::test]
async fn marketing_campaign_create_denies_without_records_write_before_mutation() {
    review::account::with_system(|system| async move {
        let p = review::setup_with_finance(system, false).await;
        grant_marketing_without_records_write(&p).await;
        let app = command_router(&p);
        let db = p.system.holdings[0].raw();

        let denied = app
            .oneshot(command_request(
                "/api/v1/holdings/acme/marketing/campaigns",
                &p,
                "campaign-no-records-write",
                serde_json::json!({"code": "DENIEDWRITE", "name": "Denied write demand"}),
            ))
            .await
            .unwrap();
        let status = denied.status();
        let denied = json(denied).await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{denied}");
        assert_eq!(denied["error"]["code"], "PERMISSION_REQUIRED", "{denied}");
        assert_eq!(
            sqlx::query_scalar::<_, i64>(
                "SELECT count(*) FROM marketing_campaigns WHERE company_id='company' AND code='DENIEDWRITE'",
            )
            .fetch_one(db)
            .await
            .unwrap(),
            0
        );
        assert_eq!(effects(&p, "campaign-no-records-write").await, (0, 0, 0));
    })
    .await;
}

#[tokio::test]
async fn marketing_campaign_create_denies_without_module_before_mutation() {
    review::account::with_system(|system| async move {
        let p = review::setup_with_finance(system, false).await;
        grant_marketing_without_module(&p).await;
        let app = command_router(&p);
        let db = p.system.holdings[0].raw();

        let denied = app
            .oneshot(command_request(
                "/api/v1/holdings/acme/marketing/campaigns",
                &p,
                "campaign-no-module",
                serde_json::json!({"code": "DENIEDMODULE", "name": "Denied module demand"}),
            ))
            .await
            .unwrap();
        let status = denied.status();
        let denied = json(denied).await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{denied}");
        assert_eq!(denied["error"]["code"], "MODULE_UNAVAILABLE", "{denied}");
        assert_eq!(
            sqlx::query_scalar::<_, i64>(
                "SELECT count(*) FROM marketing_campaigns WHERE company_id='company' AND code='DENIEDMODULE'",
            )
            .fetch_one(db)
            .await
            .unwrap(),
            0
        );
        assert_eq!(effects(&p, "campaign-no-module").await, (0, 0, 0));
    })
    .await;
}

#[tokio::test]
async fn marketing_lead_command_creates_campaign_candidate_and_asset_with_replay() {
    review::account::with_system(|system| async move {
        let p = review::setup_with_finance(system, false).await;
        grant_marketing(&p).await;
        seed_marketing(&p).await;
        let app = command_router(&p);
        let db = p.system.holdings[0].raw();

        // Campaign create through the normalized native body.
        let path = "/api/v1/holdings/acme/marketing/campaigns";
        let campaign = serde_json::json!({"code": "SPRING", "name": "Spring demand"});
        let created = app
            .clone()
            .oneshot(command_request(path, &p, "campaign-create", campaign.clone()))
            .await
            .unwrap();
        assert_eq!(created.status(), StatusCode::OK);
        let created = json(created).await;
        assert_eq!(created["data"]["id"], "campaign-campaign-create");
        assert_eq!(created["data"]["code"], "SPRING");
        assert_eq!(created["data"]["name"], "Spring demand");
        assert_eq!(created["data"]["version"], 1);
        let stored: (String, String) = sqlx::query_as(
            "SELECT code,name FROM marketing_campaigns \
             WHERE id='campaign-campaign-create' AND company_id='company'",
        )
        .fetch_one(db)
        .await
        .unwrap();
        assert_eq!(stored, ("SPRING".into(), "Spring demand".into()));
        assert_eq!(effects(&p, "campaign-create").await, (1, 1, 1));

        let replay = app
            .clone()
            .oneshot(command_request(path, &p, "campaign-create", campaign))
            .await
            .unwrap();
        assert_eq!(replay.status(), StatusCode::OK);
        assert_eq!(json(replay).await["data"]["id"], "campaign-campaign-create");
        assert_eq!(
            sqlx::query_scalar::<_, i64>(
                "SELECT count(*) FROM marketing_campaigns WHERE company_id='company' AND code='SPRING'",
            )
            .fetch_one(db)
            .await
            .unwrap(),
            1
        );

        let duplicate = app
            .clone()
            .oneshot(command_request(
                path,
                &p,
                "campaign-duplicate",
                serde_json::json!({"code": "SPRING", "name": "Other demand"}),
            ))
            .await
            .unwrap();
        let status = duplicate.status();
        let duplicate = json(duplicate).await;
        assert_eq!(status, StatusCode::CONFLICT, "{duplicate}");
        assert_eq!(duplicate["error"]["code"], "MARKETING_CAMPAIGN_CODE_TAKEN");

        // Candidate capture consumes the approved active form in the selected
        // branch workspace.
        let path = "/api/v1/holdings/acme/marketing/leads";
        let candidate = serde_json::json!({
            "formId": "form-company",
            "formVersion": 1,
            "branchId": "branch",
            "contactName": "Synthetic new lead",
            "contactDetail": "new-lead@example.test",
            "consentEvidence": "Visitor consent accepted",
            "attribution": {"campaign": "SPRING", "source": "web"},
            "brief": "Requested a callback"
        });
        let created = app
            .clone()
            .oneshot(branch_command_request(
                path,
                &p,
                "candidate-create",
                candidate.clone(),
            ))
            .await
            .unwrap();
        assert_eq!(created.status(), StatusCode::OK);
        let created = json(created).await;
        assert_eq!(created["data"]["id"], "marketing-candidate-candidate-create");
        assert_eq!(created["data"]["status"], "pending");
        assert_eq!(created["data"]["version"], 1);
        let stored: (String, String, i64) = sqlx::query_as(
            "SELECT status,contact_name,version FROM marketing_lead_candidates \
             WHERE id='marketing-candidate-candidate-create'",
        )
        .fetch_one(db)
        .await
        .unwrap();
        assert_eq!(stored, ("pending".into(), "Synthetic new lead".into(), 1));
        assert_eq!(
            sqlx::query_scalar::<_, String>(
                "SELECT event_type FROM marketing_engagement_events \
                 WHERE candidate_id='marketing-candidate-candidate-create'",
            )
            .fetch_all(db)
            .await
            .unwrap(),
            vec!["form_submit".to_string()]
        );
        assert_eq!(effects(&p, "candidate-create").await, (1, 1, 1));

        let replay = app
            .clone()
            .oneshot(branch_command_request(
                path,
                &p,
                "candidate-create",
                candidate,
            ))
            .await
            .unwrap();
        assert_eq!(replay.status(), StatusCode::OK);
        assert_eq!(
            json(replay).await["data"]["id"],
            "marketing-candidate-candidate-create"
        );
        assert_eq!(
            sqlx::query_scalar::<_, i64>(
                "SELECT count(*) FROM marketing_engagement_events \
                 WHERE candidate_id='marketing-candidate-candidate-create'",
            )
            .fetch_one(db)
            .await
            .unwrap(),
            1
        );

        // Asset draft creation keeps the browser envelope on the router, which
        // strips `entity` before the exact native parse.
        let path = "/api/v1/holdings/acme/marketing/assets";
        let asset = serde_json::json!({
            "entity": "asset",
            "kind": "content",
            "name": "Launch content",
            "configuration": {"reference": "Launch brief"},
            "preview": {"summary": "Launch summary"}
        });
        let created = app
            .clone()
            .oneshot(command_request(path, &p, "asset-create", asset.clone()))
            .await
            .unwrap();
        assert_eq!(created.status(), StatusCode::OK);
        let created = json(created).await;
        assert_eq!(created["data"]["id"], "marketing-content-asset-create");
        assert_eq!(created["data"]["status"], "draft");
        assert_eq!(created["data"]["version"], 1);
        let stored: (String, String, String) = sqlx::query_as(
            "SELECT status,kind,configuration_json FROM marketing_assets \
             WHERE id='marketing-content-asset-create'",
        )
        .fetch_one(db)
        .await
        .unwrap();
        assert_eq!(stored.0, "draft");
        assert_eq!(stored.1, "content");
        assert!(stored.2.contains("Launch brief"));
        let event: (i64, String, String) = sqlx::query_as(
            "SELECT version,action,status FROM marketing_asset_events \
             WHERE asset_id='marketing-content-asset-create'",
        )
        .fetch_one(db)
        .await
        .unwrap();
        assert_eq!(event, (1, "create".into(), "draft".into()));
        assert_eq!(effects(&p, "asset-create").await, (1, 1, 1));

        let replay = app
            .clone()
            .oneshot(command_request(path, &p, "asset-create", asset))
            .await
            .unwrap();
        assert_eq!(replay.status(), StatusCode::OK);
        assert_eq!(
            json(replay).await["data"]["id"],
            "marketing-content-asset-create"
        );
        assert_eq!(
            sqlx::query_scalar::<_, i64>(
                "SELECT count(*) FROM marketing_asset_events \
                 WHERE asset_id='marketing-content-asset-create'",
            )
            .fetch_one(db)
            .await
            .unwrap(),
            1
        );
    })
    .await;
}

#[tokio::test]
async fn marketing_lead_command_reviews_assets_with_independent_review_and_settlement() {
    review::account::with_system(|system| async move {
        let p = review::setup_with_finance(system, false).await;
        grant_marketing(&p).await;
        seed_marketing(&p).await;
        seed_marketing_review_assets(&p).await;
        let app = command_router(&p);
        let db = p.system.holdings[0].raw();
        let path = "/api/v1/holdings/acme/marketing/assets/content-review/changes";
        let activate = serde_json::json!({
            "action": "activate",
            "expectedVersion": 1,
            "reason": "Independent activation review"
        });

        let reviewed = app
            .clone()
            .oneshot(command_request(path, &p, "asset-activate", activate.clone()))
            .await
            .unwrap();
        assert_eq!(reviewed.status(), StatusCode::OK);
        let reviewed = json(reviewed).await;
        assert_eq!(reviewed["data"]["id"], "content-review");
        assert_eq!(reviewed["data"]["status"], "active");
        assert_eq!(reviewed["data"]["version"], 2);
        let stored: (String, String, i64) = sqlx::query_as(
            "SELECT status,reviewed_by,version FROM marketing_assets WHERE id='content-review'",
        )
        .fetch_one(db)
        .await
        .unwrap();
        assert_eq!(stored, ("active".into(), "fixture-a".into(), 2));
        let event: (i64, String, String) = sqlx::query_as(
            "SELECT version,action,status FROM marketing_asset_events WHERE asset_id='content-review'",
        )
        .fetch_one(db)
        .await
        .unwrap();
        assert_eq!(event, (2, "activate".into(), "active".into()));
        assert_eq!(effects(&p, "asset-activate").await, (1, 1, 1));

        let replay = app
            .clone()
            .oneshot(command_request(path, &p, "asset-activate", activate))
            .await
            .unwrap();
        assert_eq!(replay.status(), StatusCode::OK);
        assert_eq!(json(replay).await["data"]["version"], 2);
        assert_eq!(
            sqlx::query_scalar::<_, i64>(
                "SELECT count(*) FROM marketing_asset_events WHERE asset_id='content-review'",
            )
            .fetch_one(db)
            .await
            .unwrap(),
            1
        );

        let stale = app
            .clone()
            .oneshot(command_request(
                path,
                &p,
                "asset-activate-stale",
                serde_json::json!({
                    "action": "activate",
                    "expectedVersion": 1,
                    "reason": "Second activation attempt"
                }),
            ))
            .await
            .unwrap();
        let status = stale.status();
        let stale = json(stale).await;
        assert_eq!(status, StatusCode::CONFLICT, "{stale}");
        assert_eq!(stale["error"]["code"], "MARKETING_ASSET_CHANGED");

        // The creator cannot independently activate their own draft.
        let own = app
            .clone()
            .oneshot(command_request(
                "/api/v1/holdings/acme/marketing/assets/content-own/changes",
                &p,
                "asset-activate-own",
                serde_json::json!({
                    "action": "activate",
                    "expectedVersion": 1,
                    "reason": "Self activation attempt"
                }),
            ))
            .await
            .unwrap();
        let status = own.status();
        let own = json(own).await;
        assert_eq!(status, StatusCode::CONFLICT, "{own}");
        assert_eq!(
            own["error"]["code"],
            "MARKETING_INDEPENDENT_REVIEW_REQUIRED"
        );
        assert_eq!(
            sqlx::query_scalar::<_, String>(
                "SELECT status FROM marketing_assets WHERE id='content-own'",
            )
            .fetch_one(db)
            .await
            .unwrap(),
            "draft"
        );

        // Retirement settles the existing active asset and may be performed by
        // its creator.
        let retired = app
            .oneshot(command_request(
                "/api/v1/holdings/acme/marketing/assets/form-company/changes",
                &p,
                "asset-retire",
                serde_json::json!({
                    "action": "retire",
                    "expectedVersion": 1,
                    "reason": "Superseded by the reviewed launch form"
                }),
            ))
            .await
            .unwrap();
        assert_eq!(retired.status(), StatusCode::OK);
        let retired = json(retired).await;
        assert_eq!(retired["data"]["status"], "retired");
        assert_eq!(retired["data"]["version"], 2);
        assert_eq!(
            sqlx::query_scalar::<_, String>(
                "SELECT status FROM marketing_assets WHERE id='form-company'",
            )
            .fetch_one(db)
            .await
            .unwrap(),
            "retired"
        );
        assert_eq!(effects(&p, "asset-retire").await, (1, 1, 1));
    })
    .await;
}

/// Signed denial: requests without a valid Account proof never reach the
/// owner read/command, and the wire error is opaque (no candidate data,
/// no echo of the presented proof).
#[tokio::test]
async fn marketing_lead_http_denies_unsigned_and_invalid_proof_opaquely() {
    review::account::with_system(|system| async move {
        let p = review::setup_with_finance(system, false).await;
        grant_marketing(&p).await;
        seed_marketing(&p).await;
        let app = router(&p);
        let path = "/api/v1/holdings/acme/marketing/leads/candidate-1";

        let mut unsigned = request(path, &p);
        unsigned.headers_mut().remove("cookie");
        let denied = app.clone().oneshot(unsigned).await.unwrap();
        let status = denied.status();
        let denied = json(denied).await;
        assert_eq!(status, StatusCode::UNAUTHORIZED, "{denied}");
        assert_eq!(denied["error"]["code"], "UNAUTHENTICATED");
        assert!(denied.get("data").is_none(), "{denied}");
        assert!(!denied.to_string().contains("Synthetic one"));

        let forged_token = "e".repeat(64);
        let mut forged = request(path, &p);
        forged.headers_mut().insert(
            "cookie",
            format!("__Host-erpx-product={forged_token}").parse().unwrap(),
        );
        let denied = app.clone().oneshot(forged).await.unwrap();
        let status = denied.status();
        let denied = json(denied).await;
        assert_eq!(status, StatusCode::UNAUTHORIZED, "{denied}");
        assert_eq!(denied["error"]["code"], "UNAUTHENTICATED");
        assert!(!denied.to_string().contains(&forged_token), "{denied}");
        assert!(!denied.to_string().contains("Synthetic one"));

        // An unsigned command is denied before any owner write.
        let commands = command_router(&p);
        let mut unsigned_command = command_request(
            "/api/v1/holdings/acme/marketing/leads/candidate-1/changes",
            &p,
            "engagement-unsigned",
            engagement(1),
        );
        unsigned_command.headers_mut().remove("cookie");
        let denied = commands.oneshot(unsigned_command).await.unwrap();
        let status = denied.status();
        let denied = json(denied).await;
        assert_eq!(status, StatusCode::UNAUTHORIZED, "{denied}");
        assert_eq!(denied["error"]["code"], "UNAUTHENTICATED");
        assert_eq!(
            sqlx::query_scalar::<_, i64>(
                "SELECT version FROM marketing_lead_candidates WHERE id='candidate-1'",
            )
            .fetch_one(p.system.holdings[0].raw())
            .await
            .unwrap(),
            1
        );
    })
    .await;
}

/// Opaque lines: a missing candidate, a candidate with no captured
/// `form_submit`, and a candidate with trivial consent are
/// indistinguishable on the wire. The provenanced candidate still reads.
#[tokio::test]
async fn marketing_lead_http_missing_and_unprovenanced_candidates_are_opaque() {
    review::account::with_system(|system| async move {
        let p = review::setup_with_finance(system, false).await;
        grant_marketing(&p).await;
        seed_marketing(&p).await;
        sqlx::raw_sql(
            "INSERT INTO marketing_lead_candidates(id,company_id,branch_id,department_id,form_id,form_version,contact_name,contact_detail,consent_evidence,attribution_json,brief,status,crm_lead_id,created_by,reviewed_by,version,created_at,updated_at) \
             VALUES('candidate-unprovenanced','company','branch',NULL,'form-company',1,'Synthetic two','Synthetic channel','Synthetic consent','{\"campaign\":\"AUTUMN\",\"source\":\"web\"}','Synthetic brief','pending',NULL,'fixture-a',NULL,1,101,101),\
                   ('candidate-short-consent','company','branch',NULL,'form-company',1,'Synthetic three','Synthetic channel',' x ','{\"campaign\":\"AUTUMN\",\"source\":\"web\"}','Synthetic brief','pending',NULL,'fixture-a',NULL,1,102,102);\
             INSERT INTO marketing_engagement_events(id,candidate_id,version,event_type,channel,evidence,actor_id,created_at) \
             VALUES('submission-short','candidate-short-consent',1,'form_submit','web','evidence','fixture-a',102) ON CONFLICT DO NOTHING",
        )
        .execute(p.system.holdings[0].raw())
        .await
        .unwrap();
        let app = router(&p);

        let (missing_status, missing) =
            get(&app, "/api/v1/holdings/acme/marketing/leads/candidate-missing", &p).await;
        assert_eq!(missing_status, StatusCode::NOT_FOUND, "{missing}");
        for path in [
            "/api/v1/holdings/acme/marketing/leads/candidate-unprovenanced",
            "/api/v1/holdings/acme/marketing/leads/candidate-short-consent",
        ] {
            let (status, body) = get(&app, path, &p).await;
            assert_eq!(status, missing_status, "{path}: {body}");
            assert_eq!(body, missing, "{path}: {body}");
            assert!(!body.to_string().contains("Synthetic"), "{body}");
            assert!(body.get("data").is_none(), "{body}");
        }

        let (status, body) =
            get(&app, "/api/v1/holdings/acme/marketing/leads/candidate-1", &p).await;
        assert_eq!(status, StatusCode::OK, "{body}");
        assert_eq!(body["data"]["candidate"]["id"], "candidate-1");
    })
    .await;
}

/// Enforced purchase wire for the detail read itself: without a current
/// grant the detail is denied opaquely (no candidate payload). The granted
/// counterpart is
/// `marketing_lead_http_reads_assets_and_detail_with_same_unit_purchase_history`.
/// Disabled/shadow modes serve the detail (gate skipped / always permits),
/// branching on the ambient enforcement env like the identity suite;
/// enforced denies with the TS `PACKAGE_REQUIRED` code.
#[tokio::test]
async fn marketing_lead_http_enforced_purchase_denies_detail_opaquely() {
    review::account::with_system(|system| async move {
        let p = review::setup_with_finance(system, false).await;
        grant_marketing_iam_only(&p).await;
        seed_marketing(&p).await;
        let app = router(&p);
        let denied = app
            .oneshot(request(
                "/api/v1/holdings/acme/marketing/leads/candidate-1",
                &p,
            ))
            .await
            .unwrap();
        let status = denied.status();
        let denied = json(denied).await;
        let mode = std::env::var("ERPX_COMMERCE_PACKAGE_ENFORCEMENT").unwrap_or_default();
        if mode == "enforced" {
            assert_eq!(status, StatusCode::FORBIDDEN, "{denied}");
            assert_eq!(denied["error"]["code"], "PACKAGE_REQUIRED", "{denied}");
            assert!(denied.get("data").is_none(), "{denied}");
            assert!(!denied.to_string().contains("Synthetic one"));
        } else {
            assert_eq!(status, StatusCode::OK, "{denied}");
            assert_eq!(denied["data"]["candidate"]["id"], "candidate-1", "{denied}");
        }
    })
    .await;
}

/// Captured activation survives later form retirement: the read binding
/// predicates on the activation event recorded at capture time, matching
/// the TS purchase-source witness, not the form's current status.
#[tokio::test]
async fn marketing_lead_http_detail_survives_form_retirement_via_captured_activation() {
    review::account::with_system(|system| async move {
        let p = review::setup_with_finance(system, false).await;
        grant_marketing(&p).await;
        seed_marketing(&p).await;
        sqlx::query("UPDATE marketing_assets SET status='retired',version=2 WHERE id='form-company'")
            .execute(p.system.holdings[0].raw())
            .await
            .unwrap();
        let app = router(&p);
        let detail = app
            .oneshot(request(
                "/api/v1/holdings/acme/marketing/leads/candidate-1",
                &p,
            ))
            .await
            .unwrap();
        assert_eq!(detail.status(), StatusCode::OK);
        let detail = json(detail).await;
        assert_eq!(detail["data"]["candidate"]["id"], "candidate-1");
        assert_eq!(detail["data"]["history"].as_array().unwrap().len(), 1);
    })
    .await;
}

fn route_router(p: &review::Prepared) -> axum::Router {
    let service = MarketingService::new(
        p.authorizer.clone(),
        MarketingConfiguration::new(
            erpx_platform_shared_server::public::HoldingId::new("h001").unwrap(),
            erpx_platform_shared_server::public::CompanyId::new("company").unwrap(),
        ),
        p.system.scenario.clock.clone(),
    );
    let backend = MarketingBackend::new(
        Arc::new(review::account::fixture::account::policy()),
        Arc::new(FieldServiceReadScopeHeaders),
        Arc::new(service),
    );
    marketing_route_command_http_router(vec![MarketingRouteCommandHttpTarget {
        host: "acme.example.test".into(),
        holding_slug: "acme".into(),
        origin: "https://acme.example.test".into(),
        backend: Arc::new(backend),
    }])
    .unwrap()
}

async fn seed_cost_expense(p: &review::Prepared) {
    sqlx::raw_sql(
        "INSERT INTO finance_accounts(id,company_id,chart_id,code,name,category,created_at,updated_at) \
         VALUES('expense','company','chart','600','Marketing expense','expense',0,0) ON CONFLICT DO NOTHING;\
         INSERT INTO finance_journals(id,company_id,chart_id,period_id,journal_number,entry_date,currency,status,created_by,created_at,updated_at) \
         VALUES('journal-cost','company','chart','period','J-COST-1','2026-01-01','THB','posted','fixture-a',0,0) ON CONFLICT DO NOTHING;\
         INSERT INTO finance_journal_lines(id,journal_id,account_id,debit_minor,credit_minor,base_debit_minor,base_credit_minor,ordinal) \
         VALUES('line-cost-expense','journal-cost','expense',1000,0,1000,0,0),\
               ('line-cost-cash','journal-cost','cash',0,1000,0,1000,1) ON CONFLICT DO NOTHING",
    )
    .execute(p.system.holdings[0].raw())
    .await
    .unwrap();
}

async fn seed_other_company_cost_expense(p: &review::Prepared) {
    sqlx::raw_sql(
        "INSERT INTO finance_charts(id,company_id,name,base_currency,created_by,created_at,updated_at) \
         VALUES('other-chart','other-company','Other Primary','THB','fixture-a',0,0) ON CONFLICT DO NOTHING;\
         INSERT INTO finance_periods(id,company_id,name,start_date,end_date,created_at) \
         VALUES('other-period','other-company','January','2026-01-01','2026-01-31',0) ON CONFLICT DO NOTHING;\
         INSERT INTO finance_accounts(id,company_id,chart_id,code,name,category,created_at,updated_at) \
         VALUES('other-expense','other-company','other-chart','600','Other expense','expense',0,0),\
               ('other-cash','other-company','other-chart','100','Other cash','asset',0,0) ON CONFLICT DO NOTHING;\
         INSERT INTO finance_journals(id,company_id,chart_id,period_id,journal_number,entry_date,currency,status,created_by,created_at,updated_at) \
         VALUES('journal-other-cost','other-company','other-chart','other-period','J-OTHER-COST-1','2026-01-01','THB','posted','fixture-a',0,0) ON CONFLICT DO NOTHING;\
         INSERT INTO finance_journal_lines(id,journal_id,account_id,debit_minor,credit_minor,base_debit_minor,base_credit_minor,ordinal) \
         VALUES('line-other-cost-expense','journal-other-cost','other-expense',1000,0,1000,0,0),\
               ('line-other-cost-cash','journal-other-cost','other-cash',0,1000,0,1000,1) ON CONFLICT DO NOTHING",
    )
    .execute(p.system.holdings[0].raw())
    .await
    .unwrap();
}

#[tokio::test]
async fn marketing_campaign_cost_link_replays_exactly_and_conflicts_on_changed_payload() {
    review::account::with_system(|system| async move {
        let p = review::setup_with_finance(system, false).await;
        grant_marketing(&p).await;
        seed_marketing(&p).await;
        seed_cost_expense(&p).await;
        let app = route_router(&p);
        let db = p.system.holdings[0].raw();
        let path = "/api/v1/holdings/acme/marketing";
        let link = serde_json::json!({
            "entity": "campaign",
            "action": "link-cost",
            "campaignId": "campaign-autumn",
            "journalLineId": "line-cost-expense",
            "evidence": "Synthetic posted campaign spend"
        });

        let linked = app
            .clone()
            .oneshot(command_request(path, &p, "cost-link-browser", link.clone()))
            .await
            .unwrap();
        assert_eq!(linked.status(), StatusCode::OK);
        let linked = json(linked).await;
        assert_eq!(linked["data"]["id"], "campaign-cost-cost-link-browser");
        assert_eq!(linked["data"]["version"], 1);
        let stored: (String, String, String) = sqlx::query_as(
            "SELECT campaign_id,journal_line_id,evidence FROM marketing_campaign_costs \
             WHERE id='campaign-cost-cost-link-browser'",
        )
        .fetch_one(db)
        .await
        .unwrap();
        assert_eq!(
            stored,
            (
                "campaign-autumn".into(),
                "line-cost-expense".into(),
                "Synthetic posted campaign spend".into()
            )
        );
        assert_eq!(effects(&p, "cost-link-browser").await, (1, 1, 1));

        let replay = app
            .clone()
            .oneshot(command_request(path, &p, "cost-link-browser", link))
            .await
            .unwrap();
        assert_eq!(replay.status(), StatusCode::OK);
        assert_eq!(
            json(replay).await["data"]["id"],
            "campaign-cost-cost-link-browser"
        );
        assert_eq!(
            sqlx::query_scalar::<_, i64>(
                "SELECT count(*) FROM marketing_campaign_costs WHERE company_id='company'",
            )
            .fetch_one(db)
            .await
            .unwrap(),
            1
        );
        assert_eq!(effects(&p, "cost-link-browser").await, (1, 1, 1));

        let changed = app
            .clone()
            .oneshot(command_request(
                path,
                &p,
                "cost-link-browser",
                serde_json::json!({
                    "entity": "campaign",
                    "action": "link-cost",
                    "campaignId": "campaign-autumn",
                    "journalLineId": "line-cost-expense",
                    "evidence": "Different synthetic campaign spend"
                }),
            ))
            .await
            .unwrap();
        let status = changed.status();
        let changed = json(changed).await;
        assert_eq!(status, StatusCode::CONFLICT, "{changed}");
        assert_eq!(changed["error"]["code"], "IDEMPOTENCY_CONFLICT");
        assert_eq!(
            sqlx::query_scalar::<_, i64>(
                "SELECT count(*) FROM marketing_campaign_costs WHERE company_id='company'",
            )
            .fetch_one(db)
            .await
            .unwrap(),
            1
        );
        let unchanged: (String, String, String) = sqlx::query_as(
            "SELECT campaign_id,journal_line_id,evidence FROM marketing_campaign_costs \
             WHERE id='campaign-cost-cost-link-browser'",
        )
        .fetch_one(db)
        .await
        .unwrap();
        assert_eq!(unchanged, stored);
        assert_eq!(effects(&p, "cost-link-browser").await, (1, 1, 1));
    })
    .await;
}

/// Discriminating History case for the cost link: the first link lands
/// under the active grant (the prior test's proof). Inactivating the
/// marketing grant while retaining its history right must still replay
/// the same key (normalized evidence) under the History purpose, while
/// a fresh key is denied as settle-existing work.
#[tokio::test]
async fn marketing_campaign_cost_link_replays_history_after_marketing_inactivation() {
    review::account::with_system(|system| async move {
        let p = review::setup_with_finance(system, false).await;
        grant_marketing(&p).await;
        seed_marketing(&p).await;
        seed_cost_expense(&p).await;
        let app = route_router(&p);
        let db = p.system.holdings[0].raw();
        let path = "/api/v1/holdings/acme/marketing";
        let link = serde_json::json!({
            "entity": "campaign",
            "action": "link-cost",
            "campaignId": "campaign-autumn",
            "journalLineId": "line-cost-expense",
            "evidence": "Synthetic posted campaign spend"
        });

        let linked = app
            .clone()
            .oneshot(command_request(path, &p, "cost-link-history", link.clone()))
            .await
            .unwrap();
        assert_eq!(linked.status(), StatusCode::OK);
        let linked = json(linked).await;
        assert_eq!(linked["data"]["id"], "campaign-cost-cost-link-history");
        assert_eq!(linked["data"]["version"], 1);
        assert_eq!(effects(&p, "cost-link-history").await, (1, 1, 1));

        let now = p.system.scenario.clock.now().get();
        sqlx::raw_sql(sqlx::AssertSqlSafe(format!(
            "UPDATE company_package_grants SET state='inactive',version=2,updated_at={now} \
             WHERE company_id='company' AND package_id='sales-marketing';\
             INSERT INTO company_package_grant_events(id,company_id,package_id,actor_id,request_hash,before_json,after_json,created_at) \
             SELECT 'marketing-grant-inactive-sales-marketing',company_id,package_id,'fixture-a','synthetic-request',\
             jsonb_build_object('companyId',company_id,'packageId',package_id,'packageVersion',package_version,'state','active','startsAt',starts_at,'endsAt',ends_at,'version',1,'reason',reason,'evidence',evidence),\
             jsonb_build_object('companyId',company_id,'packageId',package_id,'packageVersion',package_version,'state',state,'startsAt',starts_at,'endsAt',ends_at,'version',version,'reason',reason,'evidence',evidence),{now} \
             FROM company_package_grants WHERE company_id='company' AND package_id='sales-marketing';\
             INSERT INTO company_package_history_rights(company_id,package_id,package_version,source_event_id,source_image,source_grant_version,retained_at) \
             VALUES('company','sales-marketing',1,'marketing-grant-sales-marketing','after',1,0) ON CONFLICT DO NOTHING"
        )))
        .execute(db)
        .await
        .unwrap();
        let retained: (String, i64) = sqlx::query_as(
            "SELECT (SELECT state FROM company_package_grants \
             WHERE company_id='company' AND package_id='sales-marketing'),\
             (SELECT count(*) FROM company_package_history_rights \
             WHERE company_id='company' AND package_id='sales-marketing' AND package_version=1)",
        )
        .fetch_one(db)
        .await
        .unwrap();
        assert_eq!(retained, ("inactive".into(), 1));

        let replay = app
            .clone()
            .oneshot(command_request(
                path,
                &p,
                "cost-link-history",
                serde_json::json!({
                    "entity": "campaign",
                    "action": "link-cost",
                    "campaignId": "campaign-autumn",
                    "journalLineId": "line-cost-expense",
                    "evidence": "  Synthetic posted campaign spend  "
                }),
            ))
            .await
            .unwrap();
        assert_eq!(replay.status(), StatusCode::OK);
        let replay = json(replay).await;
        assert_eq!(replay["data"]["id"], "campaign-cost-cost-link-history");
        assert_eq!(replay["data"]["version"], 1);
        assert_eq!(
            sqlx::query_scalar::<_, i64>(
                "SELECT count(*) FROM marketing_campaign_costs WHERE company_id='company'",
            )
            .fetch_one(db)
            .await
            .unwrap(),
            1
        );
        assert_eq!(effects(&p, "cost-link-history").await, (1, 1, 1));

        let fresh = app
            .oneshot(command_request(
                path,
                &p,
                "cost-link-fresh-history",
                link,
            ))
            .await
            .unwrap();
        let status = fresh.status();
        let fresh = json(fresh).await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{fresh}");
        assert_eq!(fresh["error"]["code"], "PACKAGE_INACTIVE", "{fresh}");
        assert_eq!(
            sqlx::query_scalar::<_, i64>(
                "SELECT count(*) FROM marketing_campaign_costs WHERE company_id='company'",
            )
            .fetch_one(db)
            .await
            .unwrap(),
            1
        );
        assert_eq!(effects(&p, "cost-link-fresh-history").await, (0, 0, 0));
        assert_eq!(effects(&p, "cost-link-history").await, (1, 1, 1));
    })
    .await;
}

#[tokio::test]
async fn marketing_campaign_cost_link_denies_without_finance_read_before_mutation() {
    review::account::with_system(|system| async move {
        let p = review::setup_with_finance(system, false).await;
        grant_marketing_without_finance_read(&p).await;
        seed_marketing(&p).await;
        seed_cost_expense(&p).await;
        let app = route_router(&p);
        let db = p.system.holdings[0].raw();
        let path = "/api/v1/holdings/acme/marketing";

        let denied = app
            .oneshot(command_request(
                path,
                &p,
                "cost-link-no-finance-read",
                serde_json::json!({
                    "entity": "campaign",
                    "action": "link-cost",
                    "campaignId": "campaign-autumn",
                    "journalLineId": "line-cost-expense",
                    "evidence": "Synthetic posted campaign spend"
                }),
            ))
            .await
            .unwrap();
        let status = denied.status();
        let denied = json(denied).await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{denied}");
        assert_eq!(
            denied["error"]["code"],
            "MARKETING_FINANCE_PERMISSION_REQUIRED",
            "{denied}"
        );
        assert_eq!(
            sqlx::query_scalar::<_, i64>(
                "SELECT count(*) FROM marketing_campaign_costs WHERE company_id='company'",
            )
            .fetch_one(db)
            .await
            .unwrap(),
            0
        );
        assert_eq!(effects(&p, "cost-link-no-finance-read").await, (0, 0, 0));
    })
    .await;
}

#[tokio::test]
async fn marketing_campaign_cost_link_denies_cross_company_journal_before_mutation() {
    review::account::with_system(|system| async move {
        let p = review::setup_with_finance(system, false).await;
        grant_marketing(&p).await;
        seed_marketing(&p).await;
        seed_cost_expense(&p).await;
        seed_other_company_cost_expense(&p).await;
        let app = route_router(&p);
        let db = p.system.holdings[0].raw();
        let path = "/api/v1/holdings/acme/marketing";

        let denied = app
            .oneshot(command_request(
                path,
                &p,
                "cost-link-cross-company",
                serde_json::json!({
                    "entity": "campaign",
                    "action": "link-cost",
                    "campaignId": "campaign-autumn",
                    "journalLineId": "line-other-cost-expense",
                    "evidence": "Synthetic posted campaign spend"
                }),
            ))
            .await
            .unwrap();
        let status = denied.status();
        let denied = json(denied).await;
        assert_eq!(status, StatusCode::CONFLICT, "{denied}");
        assert_eq!(
            denied["error"]["code"],
            "MARKETING_FINANCE_LINK_GUARD_FAILED",
            "{denied}"
        );
        assert_eq!(
            sqlx::query_scalar::<_, i64>(
                "SELECT count(*) FROM marketing_campaign_costs WHERE company_id='company'",
            )
            .fetch_one(db)
            .await
            .unwrap(),
            0
        );
        assert_eq!(effects(&p, "cost-link-cross-company").await, (0, 0, 0));
    })
    .await;
}

#[tokio::test]
async fn marketing_campaign_cost_link_revoked_finance_replay_denied_before_replay_success() {
    review::account::with_system(|system| async move {
        let p = review::setup_with_finance(system, false).await;
        grant_marketing(&p).await;
        seed_marketing(&p).await;
        seed_cost_expense(&p).await;
        let app = route_router(&p);
        let db = p.system.holdings[0].raw();
        let path = "/api/v1/holdings/acme/marketing";
        let link = serde_json::json!({
            "entity": "campaign",
            "action": "link-cost",
            "campaignId": "campaign-autumn",
            "journalLineId": "line-cost-expense",
            "evidence": "Synthetic posted campaign spend"
        });

        let linked = app
            .clone()
            .oneshot(command_request(
                path,
                &p,
                "cost-link-revoked-replay",
                link.clone(),
            ))
            .await
            .unwrap();
        assert_eq!(linked.status(), StatusCode::OK);
        let linked = json(linked).await;
        assert_eq!(linked["data"]["id"], "campaign-cost-cost-link-revoked-replay");
        assert_eq!(linked["data"]["version"], 1);
        assert_eq!(
            sqlx::query_scalar::<_, i64>(
                "SELECT count(*) FROM marketing_campaign_costs WHERE company_id='company'",
            )
            .fetch_one(db)
            .await
            .unwrap(),
            1
        );
        assert_eq!(effects(&p, "cost-link-revoked-replay").await, (1, 1, 1));

        sqlx::raw_sql(
            "INSERT INTO iam_role_revisions(company_id,role_id,revision,permissions_json,grantable_json,scopes_json,created_by,created_at) \
             VALUES('*','custom_finance_review',3,'[\"records.read\",\"records.write\",\"module.marketing.read\"]','[]','[\"holding\"]','fixture',0);\
             UPDATE iam_roles SET published_revision=3 WHERE company_id='*' AND id='custom_finance_review'",
        )
        .execute(db)
        .await
        .unwrap();

        let replay = app
            .oneshot(command_request(path, &p, "cost-link-revoked-replay", link))
            .await
            .unwrap();
        let status = replay.status();
        let replay = json(replay).await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{replay}");
        assert_eq!(
            replay["error"]["code"],
            "MARKETING_FINANCE_PERMISSION_REQUIRED",
            "{replay}"
        );
        assert_eq!(
            sqlx::query_scalar::<_, i64>(
                "SELECT count(*) FROM marketing_campaign_costs WHERE company_id='company'",
            )
            .fetch_one(db)
            .await
            .unwrap(),
            1
        );
        assert_eq!(effects(&p, "cost-link-revoked-replay").await, (1, 1, 1));
    })
    .await;
}

#[tokio::test]
async fn marketing_lead_http_selects_second_enrolled_company_and_denies_spoofed_contexts() {
    review::account::with_system(|system| async move {
        let p = review::setup_with_finance(system, false).await;
        grant_marketing(&p).await;
        grant_second_company(&p).await;
        seed_marketing(&p).await;
        seed_second_company_marketing(&p).await;
        let db = p.system.holdings[0].raw();
        let second_company = "company2";
        let second_assignment = "finance-fixture-a-company2";
        let app = lead_router(&p, multi_company_configuration());
        let commands = lead_command_router(&p, multi_company_configuration());

        let (status, assets) = get_for(
            &app,
            "/api/v1/holdings/acme/marketing/assets",
            &p,
            second_company,
            second_assignment,
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{assets}");
        assert_eq!(assets["data"]["assets"].as_array().unwrap().len(), 1);
        assert_eq!(assets["data"]["assets"][0]["id"], "form-company-2");

        let (status, detail) = get_for(
            &app,
            "/api/v1/holdings/acme/marketing/leads/candidate-2",
            &p,
            second_company,
            second_assignment,
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{detail}");
        assert_eq!(detail["data"]["candidate"]["id"], "candidate-2");
        assert_eq!(detail["data"]["history"].as_array().unwrap().len(), 1);

        let (missing_status, missing) = get_for(
            &app,
            "/api/v1/holdings/acme/marketing/leads/candidate-missing",
            &p,
            second_company,
            second_assignment,
        )
        .await;
        assert_eq!(missing_status, StatusCode::NOT_FOUND, "{missing}");
        for path in [
            "/api/v1/holdings/acme/marketing/leads/candidate-1",
            "/api/v1/holdings/acme/marketing/leads/candidate-other",
        ] {
            let (status, body) =
                get_for(&app, path, &p, second_company, second_assignment).await;
            assert_eq!(status, missing_status, "{path}: {body}");
            assert_eq!(body, missing, "{path}: {body}");
            assert!(!body.to_string().contains("Synthetic"), "{body}");
        }

        let path = "/api/v1/holdings/acme/marketing/leads/candidate-2/changes";
        let recorded = commands
            .clone()
            .oneshot(command_request_for(
                path,
                &p,
                "engagement-company2",
                engagement(1),
                second_company,
                second_assignment,
            ))
            .await
            .unwrap();
        assert_eq!(recorded.status(), StatusCode::OK);
        let recorded = json(recorded).await;
        assert_eq!(recorded["data"]["id"], "candidate-2");
        assert_eq!(recorded["data"]["version"], 2);
        assert_eq!(effects(&p, "engagement-company2").await, (1, 1, 1));
        assert_eq!(
            sqlx::query_scalar::<_, i64>(
                "SELECT count(*) FROM marketing_engagement_events WHERE candidate_id='candidate-2'",
            )
            .fetch_one(db)
            .await
            .unwrap(),
            2
        );
        assert_eq!(
            sqlx::query_scalar::<_, i64>(
                "SELECT version FROM marketing_lead_candidates WHERE id='candidate-1'",
            )
            .fetch_one(db)
            .await
            .unwrap(),
            1
        );

        let replay = commands
            .clone()
            .oneshot(command_request_for(
                path,
                &p,
                "engagement-company2",
                engagement(1),
                second_company,
                second_assignment,
            ))
            .await
            .unwrap();
        assert_eq!(replay.status(), StatusCode::OK);
        assert_eq!(json(replay).await["data"]["version"], 2);
        assert_eq!(
            sqlx::query_scalar::<_, i64>(
                "SELECT count(*) FROM marketing_engagement_events WHERE candidate_id='candidate-2'",
            )
            .fetch_one(db)
            .await
            .unwrap(),
            2
        );
        assert_eq!(effects(&p, "engagement-company2").await, (1, 1, 1));

        let single = router(&p);
        let (status, assets) = get(&single, "/api/v1/holdings/acme/marketing/assets", &p).await;
        assert_eq!(status, StatusCode::OK, "{assets}");
        assert_eq!(assets["data"]["assets"][0]["id"], "form-company");

        let (status, body) = get_for(
            &app,
            "/api/v1/holdings/acme/marketing/leads/candidate-2",
            &p,
            second_company,
            "finance-fixture-a",
        )
        .await;
        assert_denied(status, &body);
        assert!(!body.to_string().contains("Synthetic second"), "{body}");

        let denied = commands
            .clone()
            .oneshot(command_request_for(
                path,
                &p,
                "engagement-spoofed",
                engagement(2),
                second_company,
                "finance-fixture-a",
            ))
            .await
            .unwrap();
        let status = denied.status();
        let denied = json(denied).await;
        assert_denied(status, &denied);

        let replay = commands
            .clone()
            .oneshot(command_request_for(
                path,
                &p,
                "engagement-company2",
                engagement(1),
                second_company,
                "finance-fixture-a",
            ))
            .await
            .unwrap();
        let status = replay.status();
        let replay = json(replay).await;
        assert_denied(status, &replay);

        let (status, body) = get_for(
            &app,
            "/api/v1/holdings/acme/marketing/leads/candidate-other",
            &p,
            "other-company",
            second_assignment,
        )
        .await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
        assert_eq!(body["error"]["code"], "MARKETING_SCOPE_REQUIRED", "{body}");
        assert!(body.get("data").is_none(), "{body}");
        assert!(!body.to_string().contains("Synthetic other"), "{body}");

        let denied = commands
            .clone()
            .oneshot(command_request_for(
                path,
                &p,
                "engagement-other-company",
                engagement(2),
                "other-company",
                second_assignment,
            ))
            .await
            .unwrap();
        let status = denied.status();
        let denied = json(denied).await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{denied}");
        assert_eq!(
            denied["error"]["code"],
            "MARKETING_SCOPE_REQUIRED",
            "{denied}"
        );
        assert!(denied.get("data").is_none(), "{denied}");

        let (status, body) = get_for(
            &single,
            "/api/v1/holdings/acme/marketing/leads/candidate-2",
            &p,
            second_company,
            second_assignment,
        )
        .await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
        assert_eq!(body["error"]["code"], "MARKETING_SCOPE_REQUIRED", "{body}");
        assert!(body.get("data").is_none(), "{body}");
        assert!(!body.to_string().contains("Synthetic second"), "{body}");

        let denied = command_router(&p)
            .oneshot(command_request_for(
                path,
                &p,
                "engagement-single-company",
                engagement(2),
                second_company,
                second_assignment,
            ))
            .await
            .unwrap();
        let status = denied.status();
        let denied = json(denied).await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{denied}");
        assert_eq!(
            denied["error"]["code"],
            "MARKETING_SCOPE_REQUIRED",
            "{denied}"
        );
        assert!(denied.get("data").is_none(), "{denied}");

        assert_eq!(
            sqlx::query_scalar::<_, i64>(
                "SELECT version FROM marketing_lead_candidates WHERE id='candidate-2'",
            )
            .fetch_one(db)
            .await
            .unwrap(),
            2
        );
        assert_eq!(
            sqlx::query_scalar::<_, i64>(
                "SELECT count(*) FROM marketing_engagement_events WHERE candidate_id='candidate-2'",
            )
            .fetch_one(db)
            .await
            .unwrap(),
            2
        );
        assert_eq!(
            sqlx::query_scalar::<_, i64>(
                "SELECT count(*) FROM marketing_engagement_events WHERE candidate_id='candidate-1'",
            )
            .fetch_one(db)
            .await
            .unwrap(),
            1
        );
        assert_eq!(effects(&p, "engagement-company2").await, (1, 1, 1));
        assert_eq!(effects(&p, "engagement-spoofed").await, (0, 0, 0));
        assert_eq!(effects(&p, "engagement-other-company").await, (0, 0, 0));
        assert_eq!(effects(&p, "engagement-single-company").await, (0, 0, 0));
    })
    .await;
}
