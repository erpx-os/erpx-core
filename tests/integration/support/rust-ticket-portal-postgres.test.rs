#![allow(dead_code)]
//! Native Support customer ticket-portal workflow over leased PostgreSQL.
//!
//! Covers prepare -> independent decision -> response -> customer projection ->
//! acknowledgement with the real owner rows, receipts and package authority.
//! No TypeScript writer is invoked.
#[path = "../../support/finance/review-composition.rs"]
mod review;

use erpx_platform_shared_server::public::Clock;
use erpx_support_server::public::ticket_portal::{
    PgTicketPortal, PortalActor, PortalCustomer, decide, prepare, respond,
};
use serde_json::json;

#[tokio::test]
async fn ticket_portal_prepare_decide_respond_project_and_acknowledge() {
    review::account::with_system(|system| async move {
        let p = review::setup_with_finance(system, false).await;
        let pool = &p.system.holdings[0];
        let now = p.system.scenario.clock.now().get();
        let expires = now + 3_600_000;
        sqlx::raw_sql(
            "INSERT INTO iam_roles(company_id,id,name,built_in,published_revision,status)VALUES('*','custom_support_manager','Synthetic Support manager',false,1,'active') ON CONFLICT DO NOTHING;\
             INSERT INTO iam_role_revisions(company_id,role_id,revision,permissions_json,grantable_json,scopes_json,created_by,created_at)VALUES('*','custom_support_manager',1,'[\"records.read\",\"records.write\",\"support.read\",\"support.create\",\"support.work\",\"support.manage\",\"commerce.read\",\"module.support.read\"]','[]','[\"holding\",\"branch\",\"department\"]','synthetic-fixture',0) ON CONFLICT DO NOTHING;\
             INSERT INTO hr_people(id,user_id,company_id,legal_name,country_code,status,version,created_by,created_at,updated_at)VALUES('person-a','fixture-a','company','Synthetic Portal Preparer','TH','active',1,'synthetic-fixture',0,0),('person-b','fixture-b','company','Synthetic Portal Reviewer','TH','active',1,'synthetic-fixture',0,0) ON CONFLICT DO NOTHING;\
             INSERT INTO hr_engagements(id,person_id,company_id,worker_type,employment_type,status,start_date,end_date,job_title,currency,version,created_by,created_at,updated_at)VALUES('engagement-a','person-a','company','employee','salaried','active','2026-01-01',NULL,'Support','THB',1,'synthetic-fixture',0,0),('engagement-b','person-b','company','employee','salaried','active','2026-01-01',NULL,'Support','THB',1,'synthetic-fixture',0,0) ON CONFLICT DO NOTHING;\
             INSERT INTO iam_members(company_id,user_id,principal_id,person_id,status,login_policy,version)VALUES('company','fixture-a','local:fixture-a','person-a','active','local',1),('company','fixture-b','local:fixture-b','person-b','active','local',1) ON CONFLICT DO NOTHING;",
        )
        .execute(pool.raw())
        .await
        .unwrap();
        for (user, assignment) in [
            ("fixture-a", "portal-support-a"),
            ("fixture-b", "portal-support-b"),
        ] {
            sqlx::query(
                "INSERT INTO assignments(id,user_id,role,modules_json,company_id,valid_from,valid_until,version,scope_kind)VALUES($1,$2,'custom_support_manager','[\"support\"]','company',$3,$4,3,'holding')",
            )
            .bind(assignment)
            .bind(user)
            .bind(0_i64)
            .bind(9_007_199_254_740_991_i64)
            .execute(pool.raw())
            .await
            .unwrap();
        }
        let mut tx = pool.raw().begin().await.unwrap();
        sqlx::query(
            "INSERT INTO company_package_grants(company_id,package_id,package_version,state,starts_at,ends_at,version,reason,evidence,updated_at)VALUES\
             ('company','support',1,'active',0,$1,1,'Synthetic reviewed support purchase','public synthetic evidence',$2),\
             ('company','support-portal',1,'active',0,$1,1,'Synthetic reviewed portal purchase','public synthetic evidence',$2)\
             ON CONFLICT(company_id,package_id) DO NOTHING",
        )
        .bind(expires)
        .bind(now)
        .execute(&mut *tx)
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO company_package_grant_events(id,company_id,package_id,actor_id,request_hash,before_json,after_json,created_at)\
             SELECT 'portal-support-grant','company','support','fixture-a','synthetic-request',NULL::jsonb,\
               jsonb_build_object('companyId','company','packageId','support','packageVersion',1,'state','active','startsAt',0,'endsAt',$1,'version',1,'reason','Synthetic reviewed support purchase','evidence','public synthetic evidence'),$2 \
             UNION ALL \
             SELECT 'portal-portal-grant','company','support-portal','fixture-a','synthetic-request',NULL::jsonb,\
               jsonb_build_object('companyId','company','packageId','support-portal','packageVersion',1,'state','active','startsAt',0,'endsAt',$1,'version',1,'reason','Synthetic reviewed portal purchase','evidence','public synthetic evidence'),$2",
        )
        .bind(expires)
        .bind(now)
        .execute(&mut *tx)
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO support_tickets(id,company_id,branch_id,department_id,source_kind,title,issue,owner_id,due_date,status,version,created_by,created_at,updated_at)VALUES\
             ('ticket-portal-1','company','branch',NULL,'general','Reviewed portal ticket','Private original issue','fixture-a','2026-11-20','open',3,'fixture-a',$1,$1)",
        )
        .bind(now)
        .execute(&mut *tx)
        .await
        .unwrap();
        tx.commit().await.unwrap();

        let preparer = PortalActor {
            company_id: "company".into(),
            branch_id: None,
            department_id: None,
            user_id: "fixture-a".into(),
            assignment_id: "portal-support-a".into(),
            role: "custom_support_manager".into(),
            support_manage: true,
        };
        let reviewer = PortalActor {
            user_id: "fixture-b".into(),
            assignment_id: "portal-support-b".into(),
            ..preparer.clone()
        };
        let customer = PortalCustomer {
            user_id: "fixture-a".into(),
            email: "a@example.test".into(),
            holding_id: Some("h001".into()),
        };
        let authority = json!({"companyId":"company","kind":"synthetic-support-manager"}).to_string();
        let prepare_body = json!({
            "ticketId":"ticket-portal-1",
            "ticketVersion":3,
            "customerName":"Synthetic Portal Customer",
            "email":"a@example.test",
            "subject":"Reviewed customer portal update",
            "summary":"Only this reviewed summary leaves the internal Helpdesk.",
            "expiresAt":expires,
            "reason":"Current Support manager prepared the reviewed customer access"
        });
        let review_body = json!({
            "expectedVersion":1,
            "action":"approve",
            "reason":"A different current Support manager approved the reviewed access"
        });
        let response_body = json!({
            "expectedBindingVersion":2,
            "expectedResponseVersion":0,
            "message":"The reviewed customer response is published.",
            "reason":"A different current Support manager published the response"
        });
        let acknowledgement_body = json!({
            "expectedBindingVersion":2,
            "responseId":"support-portal-response-portal-respond-1",
            "responseVersion":1,
            "note":"The verified customer acknowledged the exact published response"
        });

        let mut tx = pool
            .raw()
            .begin_with("BEGIN ISOLATION LEVEL SERIALIZABLE")
            .await
            .unwrap();
        {
            let mut portal = PgTicketPortal::new(&mut tx, authority, now);
            let prepared = prepare(
                &mut portal,
                &preparer,
                &prepare_body,
                "portal-prepare-1",
            )
            .await
            .unwrap();
            assert_eq!(
                prepared,
                json!({"id":"support-portal-portal-prepare-1","status":"draft","version":1})
            );
            let same_person = decide(
                &mut portal,
                &preparer,
                "support-portal-portal-prepare-1",
                &review_body,
                "portal-approve-same-person",
            )
            .await
            .unwrap_err();
            assert_eq!(
                same_person.code,
                "INDEPENDENT_SUPPORT_PORTAL_REVIEW_REQUIRED"
            );
            let approved = decide(
                &mut portal,
                &reviewer,
                "support-portal-portal-prepare-1",
                &review_body,
                "portal-approve-1",
            )
            .await
            .unwrap();
            assert_eq!(
                approved,
                json!({"id":"support-portal-portal-prepare-1","status":"approved","version":2})
            );
            let response = respond(
                &mut portal,
                &reviewer,
                "support-portal-portal-prepare-1",
                &response_body,
                "portal-respond-1",
            )
            .await
            .unwrap();
            assert_eq!(
                response,
                json!({
                    "id":"support-portal-response-portal-respond-1",
                    "bindingId":"support-portal-portal-prepare-1",
                    "version":1,
                    "status":"published",
                    "message":"The reviewed customer response is published.",
                    "publishedAt":now
                })
            );
            let projection = portal.projection(&customer).await.unwrap();
            assert!(projection.schema_available);
            assert_eq!(projection.items.len(), 1);
            assert_eq!(projection.items[0].id, "support-portal-portal-prepare-1");
            assert_eq!(
                projection.items[0]
                    .response
                    .as_ref()
                    .map(|response| response.message.as_str()),
                Some("The reviewed customer response is published.")
            );
            let replayed = prepare(
                &mut portal,
                &preparer,
                &prepare_body,
                "portal-prepare-1",
            )
            .await
            .unwrap();
            assert_eq!(replayed, prepared);
        }
        tx.commit().await.unwrap();
        acknowledge_as_enrolled_customer(&p, now, expires, &acknowledgement_body).await;

        let binding: (String, i64) = sqlx::query_as(
            "SELECT status,version FROM support_ticket_portal_bindings WHERE id='support-portal-portal-prepare-1'",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(binding, ("approved".to_string(), 2));
        let responses: i64 = sqlx::query_scalar(
            "SELECT count(*)::bigint FROM support_ticket_portal_responses WHERE binding_id='support-portal-portal-prepare-1'",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(responses, 1);
        let acks: i64 = sqlx::query_scalar(
            "SELECT count(*)::bigint FROM support_ticket_portal_acknowledgements WHERE binding_id='support-portal-portal-prepare-1'",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(acks, 1);
        let receipts: i64 = sqlx::query_scalar(
            "SELECT count(*)::bigint FROM command_receipts WHERE record_id='support-portal-portal-prepare-1' AND operation IN ('support.ticket-portal.prepare','support.ticket-portal.approve','support.ticket-portal.respond')",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(receipts, 3);
    })
    .await;
}

async fn acknowledge_as_enrolled_customer(
    p: &review::Prepared,
    now: i64,
    expires: i64,
    payload: &serde_json::Value,
) {
    use axum::{
        body::{Body, to_bytes},
        http::{Request, StatusCode},
    };
    use erpx_platform_composition::{
        finance_journal_detail_http::FinanceJournalReadScopeHeaders,
        support_workspace::{
            SupportWorkspaceBackend, SupportWorkspaceConfiguration, SupportWorkspaceService,
            SupportWorkspaceServiceInput,
        },
    };
    use erpx_platform_shared_server::public::{CompanyId, HoldingId};
    use erpx_support_server::public::ticket_portal_http::{
        TicketPortalHttpTarget, ticket_portal_http_router,
    };
    use std::sync::Arc;
    use tower::ServiceExt;

    // The fixture already recorded a read for this customer at the earlier tick.
    let now = now + 1;
    p.system
        .scenario
        .clock
        .0
        .store(now, std::sync::atomic::Ordering::SeqCst);

    // Existing installed Portal child credential format: raw session token,
    // exact audience host and an active device's linked Account parent.
    let control = p.system.control.raw();
    let pool = p.system.holdings[0].raw();
    sqlx::raw_sql(sqlx::AssertSqlSafe(format!(r#"
        INSERT INTO session(id,"expiresAt",token,"createdAt","updatedAt","userId") VALUES
            ('portal-parent',to_char(to_timestamp({expires}::double precision/1000) AT TIME ZONE 'UTC','YYYY-MM-DD"T"HH24:MI:SS.MS"Z"'),'fixture-parent-token','2026-01-01T00:00:00.000Z','2026-01-01T00:00:00.000Z','fixture-a'),
            ('portal-child',to_char(to_timestamp({expires}::double precision/1000) AT TIME ZONE 'UTC','YYYY-MM-DD"T"HH24:MI:SS.MS"Z"'),'fixture-customer-token','2026-01-01T00:00:00.000Z','2026-01-01T00:00:00.000Z','fixture-a');
        INSERT INTO sso_session_bindings(session_id,audience,environment,parent_session_id,authenticated_at,absolute_expires_at) VALUES
            ('portal-parent','account','development',NULL,{now},{expires}),
            ('portal-child','acme.example.test','development','portal-parent',{now},{expires});
        INSERT INTO account_device_browsers(id,active_session_id,revision,updated_at) VALUES('portal-browser','portal-parent',1,{now});
        INSERT INTO account_device_accounts(session_id,browser_id,handle) VALUES('portal-parent','portal-browser','portal-handle');
    "#))).execute(control).await.unwrap();
    sqlx::raw_sql(sqlx::AssertSqlSafe(format!(r#"
        INSERT INTO finance_parties(id,company_id,kind,code,name,currency,status,version,created_at,updated_at)
            VALUES('portal-party','company','customer','PORTAL-TEST','Fixture Customer','THB','active',1,0,0);
        INSERT INTO commerce_orders(id,company_id,kind,number,party_id,currency,order_date,due_date,state,subtotal_minor,tax_minor,created_by,created_at,updated_at)
            VALUES('portal-order','company','quote','PORTAL-TEST','portal-party','THB','2026-11-01','2026-11-02','confirmed',0,0,'fixture-a',0,0);
        INSERT INTO customer_access_bindings(id,company_id,order_id,customer_id,email,expires_at,status,reason,created_by,approved_by,reviewed_at,version,created_at,updated_at)
            VALUES('installed-portal-binding','company','portal-order','portal-party','a@example.test',{expires},'approved','Fixture purchase holder','fixture-a','fixture-b',{now},2,{now},{now});
        INSERT INTO customer_access_identities(binding_id,user_id,email,bound_at)
            VALUES('installed-portal-binding','fixture-a','a@example.test',{now});
        INSERT INTO command_receipts(command_id,operation,actor_id,request_hash,record_id,result_json,created_at)
            VALUES('installed-portal-invite','customer.portal.invite','fixture-a',repeat('a',64),'installed-portal-binding','{{}}',{now});
        INSERT INTO customer_portal_invitations(id,binding_id,holding_slug,generation,email,token_hash,token_key_version,token_expires_at,state,attempts,next_attempt_at,created_by,created_at,accepted_at,accepted_user_id,command_id)
            VALUES('installed-portal-invitation','installed-portal-binding','acme',1,'a@example.test',repeat('1',64),1,{expires},'accepted',1,{now},'fixture-a',{now},{now},'fixture-a','installed-portal-invite');
    "#))).execute(pool).await.unwrap();

    let proof = review::account::login(&p.system, "a@example.test", None).await;
    let modern = review::account::child(&p.system, &proof, review::account::ACME).await;
    let other_holding = review::account::child(&p.system, &proof, review::account::NORTHSTAR).await;
    let modern_cookie = format!("__Host-erpx-product={}", modern.token.expose());
    let other_cookie = format!("__Host-erpx-product={}", other_holding.token.expose());

    let service = SupportWorkspaceService::new(SupportWorkspaceServiceInput {
        policy: Arc::new(review::account::fixture::account::policy()),
        scopes: Arc::new(FinanceJournalReadScopeHeaders),
        authorizer: p.authorizer.clone(),
        configuration: SupportWorkspaceConfiguration::new(
            HoldingId::new("h001").unwrap(),
            "acme".into(),
            CompanyId::new("company").unwrap(),
        ),
        control: p.system.control.clone(),
        holding_pool: p.system.holdings[0].clone(),
        holdings: review::account::fixture::account::holding_registry(),
        clock: p.system.scenario.clock.clone(),
    });
    let router = ticket_portal_http_router(vec![TicketPortalHttpTarget {
        host: "acme.example.test".into(),
        holding_slug: "acme".into(),
        origin: "https://acme.example.test".into(),
        backend: Arc::new(SupportWorkspaceBackend::new(Arc::new(service))),
    }])
    .unwrap();
    let call = |query: &str,
                origin: Option<&str>,
                key: Option<&str>,
                cookie: Option<&str>,
                body: String| {
        let mut request = Request::post(format!("/api/customer-portal/acme/tickets/support-portal-portal-prepare-1/acknowledgements{query}"))
            .header("host", "acme.example.test")
            .header("content-type", "text/plain;charset=UTF-8");
        if let Some(origin) = origin {
            request = request.header("origin", origin);
        }
        if let Some(key) = key {
            request = request.header("idempotency-key", key);
        }
        if let Some(cookie) = cookie {
            request = request.header("cookie", cookie);
        }
        let router = router.clone();
        async move {
            let response = router
                .oneshot(request.body(Body::from(body)).unwrap())
                .await
                .unwrap();
            let (parts, body) = response.into_parts();
            assert_eq!(parts.headers["cache-control"], "private, no-store");
            let bytes = to_bytes(body, 64 * 1024).await.unwrap();
            (
                parts.status,
                serde_json::from_slice::<serde_json::Value>(&bytes).unwrap(),
            )
        }
    };
    let origin = Some("https://acme.example.test");
    let key = Some("portal-ack-1");
    let cookie = Some("__Host-erpx-product=fixture-customer-token");
    let (status, body) = call("?extra=1", None, None, None, "".into()).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(
        body["error"]["message"],
        "Use the exact shared ticket response."
    );
    let (status, body) = call("", None, key, cookie, payload.to_string()).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert_eq!(body["error"]["code"], "ORIGIN_FORBIDDEN");
    let (status, body) = call("", origin, None, cookie, payload.to_string()).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(body["error"]["message"], "Idempotency-Key is required.");
    let (status, body) = call("", origin, key, cookie, "{".into()).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(body["error"]["code"], "INVALID_JSON");
    let (status, body) = call("", origin, key, cookie, " ".repeat(50_001)).await;
    assert_eq!(status, StatusCode::PAYLOAD_TOO_LARGE);
    assert_eq!(body["error"]["message"], "Request exceeds 49 KB.");
    let (status, body) = call("", origin, key, None, payload.to_string()).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED, "{body}");

    let read_projection = || async {
        let response = router
            .clone()
            .oneshot(
                Request::get("/api/customer-portal/acme/tickets")
                    .header("host", "acme.example.test")
                    .header("cookie", &modern_cookie)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        let (parts, body) = response.into_parts();
        let body = to_bytes(body, 64 * 1024).await.unwrap();
        assert_eq!(
            parts.status,
            StatusCode::OK,
            "{}",
            String::from_utf8_lossy(&body)
        );
        serde_json::from_slice::<serde_json::Value>(&body).unwrap()
    };
    let projection = read_projection().await;
    assert_eq!(read_projection().await, projection);
    let reads: (i64, i64) = sqlx::query_as(
        "SELECT count(*),count(DISTINCT id) FROM support_ticket_portal_reads \
         WHERE binding_id='support-portal-portal-prepare-1' AND company_id='company' \
         AND user_id='fixture-a' AND binding_version=2 AND created_at=$1",
    )
    .bind(now)
    .fetch_one(pool)
    .await
    .unwrap();
    assert_eq!(reads, (2, 2));
    assert_eq!(
        projection["data"]["items"][0]["id"],
        "support-portal-portal-prepare-1"
    );
    assert_eq!(
        projection["data"]["items"][0]["response"]["id"],
        "support-portal-response-portal-respond-1"
    );

    let (status, body) = call("", origin, key, Some(&other_cookie), payload.to_string()).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED, "{body}");
    assert!(body.get("data").is_none());

    let mut full = payload.to_string();
    full.push_str(&" ".repeat(50_000 - full.len()));
    let (status, body) = call("", origin, key, Some(&modern_cookie), full).await;
    let expected = json!({"data": {
        "id":"support-portal-ack-portal-ack-1",
        "bindingId":"support-portal-portal-prepare-1",
        "responseId":"support-portal-response-portal-respond-1",
        "responseVersion":1, "status":"acknowledged", "createdAt":now
    }});
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body, expected);
    let noisy = format!(
        r#"{{"expectedBindingVersion":2.0,"responseId":" support-portal-response-portal-respond-1 ","responseVersion":1e0,"note":{}}}"#,
        serde_json::to_string(&format!("  {}  ", payload["note"].as_str().unwrap())).unwrap(),
    );
    let (status, replay) = call("", origin, key, Some(&modern_cookie), noisy).await;
    assert_eq!(status, StatusCode::OK, "{replay}");
    assert_eq!(replay, expected);
    let (status, installed_replay) = call("", origin, key, cookie, payload.to_string()).await;
    assert_eq!(status, StatusCode::OK, "{installed_replay}");
    assert_eq!(installed_replay, expected);

    sqlx::query("UPDATE account_device_browsers SET active_session_id=NULL WHERE active_session_id=(SELECT parent_session_id FROM sso_session_bindings WHERE session_id=$1)")
        .bind(&modern.result.session_id)
        .execute(control)
        .await
        .unwrap();
    // A raw installed record must not revive this revoked modern credential.
    sqlx::query("UPDATE session SET token=$1 WHERE id='portal-child'")
        .bind(modern.token.expose())
        .execute(control)
        .await
        .unwrap();
    let (status, body) = call("", origin, key, Some(&modern_cookie), payload.to_string()).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED, "{body}");
    assert!(body.get("data").is_none());

    sqlx::query("UPDATE session SET token='fixture-customer-token' WHERE id='portal-child'")
        .execute(control)
        .await
        .unwrap();
    sqlx::query(
        "UPDATE customer_access_bindings SET status='revoked' WHERE id='installed-portal-binding'",
    )
    .execute(pool)
    .await
    .unwrap();
    let (status, body) = call("", origin, key, cookie, payload.to_string()).await;
    assert_eq!(status, StatusCode::NOT_FOUND, "{body}");
    assert!(body.get("data").is_none());
}
