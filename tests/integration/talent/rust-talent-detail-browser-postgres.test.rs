#![allow(dead_code)]
#[path = "../../support/rust-account-revocation.rs"]
mod account;

use axum::{
    Router,
    body::{Body, to_bytes},
    http::{Request, StatusCode},
};
use erpx_identity_access_server::public::effective_authority::HoldingWorkAuthorizer;
use erpx_platform_composition::{
    finance_journal_detail_http::FinanceJournalReadScopeHeaders,
    talent_detail_browser::{TalentDetailBrowserTarget, talent_detail_browser_layer},
};
use erpx_platform_shared_server::public::{Clock, HoldingId};
use erpx_talent_server::public::native_talent_detail::{
    TalentDetailBrowserAuthorization, TalentDetailTarget, router_for_holdings,
};
use serde_json::Value;
use std::{sync::Arc, time::Duration};
use tower::ServiceExt;

const HOST: &str = "acme.example.test";

async fn get(
    router: &Router,
    id: &str,
    cookie: Option<&str>,
    headers: &[(&str, &str)],
) -> (StatusCode, Value) {
    let mut request = Request::builder()
        .method("GET")
        .uri(format!(
            "/api/v1/holdings/acme/talent/applications/{id}/detail"
        ))
        .header("host", HOST);
    for (name, value) in headers {
        request = request.header(*name, *value);
    }
    if let Some(cookie) = cookie {
        request = request.header("cookie", cookie);
    }
    let response = tokio::time::timeout(
        Duration::from_secs(8),
        router.clone().oneshot(request.body(Body::empty()).unwrap()),
    )
    .await
    .expect("Talent detail request exceeded its test deadline")
    .unwrap();
    let status = response.status();
    let bytes = to_bytes(response.into_body(), 1024 * 1024).await.unwrap();
    (
        status,
        serde_json::from_slice(&bytes).unwrap_or(Value::Null),
    )
}

#[tokio::test]
async fn translator_derives_actor_and_confines_company() {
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
            INSERT INTO organization_nodes(id,kind,slug,display_name,parent_id,company_id,branch_id,status) VALUES
            ('company-a','company','acme-a','Synthetic A',NULL,'company-a',NULL,'active'),
            ('company-b','company','acme-b','Synthetic B',NULL,'company-b',NULL,'active');
            INSERT INTO iam_roles(company_id,id,name,built_in,published_revision,status)
            VALUES('*','custom_talent_reader','Synthetic Talent reader',false,1,'active');
            INSERT INTO iam_role_revisions(company_id,role_id,revision,permissions_json,grantable_json,scopes_json,created_by,created_at)
            VALUES('*','custom_talent_reader',1,'["records.read","records.review","records.write","module.talent.read","talent.documents.manage"]','[]','["holding","branch","department"]','fixture',0);
            INSERT INTO talent_requisitions(id,company_id,branch_id,department_id,job_title,openings,target_start_date,description,status,created_by,version,created_at,updated_at) VALUES
            ('req-a','company-a','branch-1','dept-1','Synthetic Engineer',1,'2027-02-01','Synthetic role','open','fixture-a',2,1,1),
            ('req-b','company-b','branch-1','dept-1','Foreign Engineer',1,'2027-02-01','Foreign role','open','fixture-b',2,1,1);
            INSERT INTO talent_candidates(id,company_id,legal_name,email,consent_evidence,consented_at,retention_until,status,created_by,version,created_at,updated_at) VALUES
            ('cand-a','company-a','Anong Synthetic','anong@example.test','Signed consent',1,'2027-01-01','active','fixture-a',1,1,1),
            ('cand-b','company-b','Boon Foreign','boon@example.test','Signed consent',1,'2027-01-01','active','fixture-b',1,1,1);
            INSERT INTO talent_applications(id,company_id,requisition_id,requisition_version,candidate_id,status,owner_id,created_by,version,created_at,updated_at) VALUES
            ('app-a','company-a','req-a',2,'cand-a','applied','fixture-a','fixture-a',1,1,1),
            ('app-b','company-b','req-b',2,'cand-b','applied','fixture-b','fixture-b',1,1,1);
            INSERT INTO talent_application_events(id,application_id,version,action,actor_id,reason,status,created_at) VALUES
            ('app-a-ev-1','app-a',1,'create','fixture-a','Synthetic application','applied',1);
            "#,
        )
        .execute(&mut *tx)
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO assignments(id,user_id,role,modules_json,company_id,valid_from,valid_until,version,scope_kind) VALUES('talent-assignment','fixture-a','custom_talent_reader','[\"talent\"]','company-a',0,9000000000000,3,'holding')",
        )
        .execute(&mut *tx)
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO active_work_contexts(session_id,user_id,company_id,assignment_id,assignment_version,revision,expires_at,updated_at) VALUES($1,'fixture-a','company-a','talent-assignment',3,7,$2,$3)",
        )
        .bind(&child.result.session_id)
        .bind(now + 3_600_000)
        .bind(now)
        .execute(&mut *tx)
        .await
        .unwrap();
        tx.commit().await.unwrap();

        let policy = Arc::new(account::fixture::account::policy());
        let holding = HoldingId::new("h001").unwrap();
        let authorizer = Arc::new(
            HoldingWorkAuthorizer::new(
                system.control.clone(),
                pool.clone(),
                holding.clone(),
                (*policy).clone(),
                clock.clone(),
                account::fixture::account::holding_registry(),
            )
            .unwrap(),
        );
        let owner = router_for_holdings(
            TalentDetailBrowserAuthorization::authorized_by_browser_layer(),
            vec![(
                TalentDetailTarget {
                    host: HOST.into(),
                    holding_slug: "acme".into(),
                },
                pool.clone(),
            )],
        )
        .unwrap();
        let router = talent_detail_browser_layer(
            owner,
            policy,
            Arc::new(FinanceJournalReadScopeHeaders),
            vec![(
                HOST.into(),
                "acme".into(),
                TalentDetailBrowserTarget {
                    authorizer,
                    holding,
                },
            )],
        );

        let (status, payload) = get(
            &router,
            "app-a",
            Some(&cookie),
            &[("x-erpx-context-company", "company-a")],
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{payload}");
        assert_eq!(payload["data"]["application"]["id"], "app-a");
        assert_eq!(payload["data"]["application"]["company_id"], "company-a");
        assert_eq!(
            payload["data"]["application"]["job_title"],
            "Synthetic Engineer"
        );
        assert_eq!(
            payload["data"]["application"]["candidate_name"],
            "Anong Synthetic"
        );
        assert_eq!(payload["data"]["history"][0]["id"], "app-a-ev-1");
        assert_eq!(payload["data"]["actorId"], "fixture-a");
        assert_eq!(payload["data"]["canReview"], true);
        assert_eq!(payload["data"]["canWrite"], true);
        assert_eq!(payload["data"]["canManageDocuments"], true);

        let (status, payload) = get(
            &router,
            "app-b",
            Some(&cookie),
            &[("x-erpx-context-company", "company-a")],
        )
        .await;
        assert_eq!(status, StatusCode::NOT_FOUND, "{payload}");
        assert_eq!(payload["error"]["code"], "TALENT_APPLICATION_NOT_FOUND");
        assert!(payload.get("data").is_none(), "{payload}");

        let (status, payload) = get(
            &router,
            "app-a",
            Some(&cookie),
            &[
                ("x-erpx-context-company", "company-b"),
                ("x-erpx-context-actor", "forged-user"),
                ("x-erpx-talent-write", "1"),
            ],
        )
        .await;
        assert_eq!(status, StatusCode::CONFLICT, "{payload}");
        assert_eq!(payload["error"]["code"], "WORK_ROLE_REQUIRED");
        assert!(payload.get("data").is_none(), "{payload}");

        let (status, payload) = get(
            &router,
            "app-a",
            Some(&cookie),
            &[
                ("x-erpx-context-company", "company-a"),
                ("x-erpx-context-actor", "forged-user"),
                ("x-erpx-talent-documents", "0"),
                ("x-erpx-talent-write", "0"),
            ],
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{payload}");
        assert_eq!(payload["data"]["actorId"], "fixture-a");
        assert_eq!(payload["data"]["canWrite"], true);
        assert_eq!(payload["data"]["canManageDocuments"], true);

        for credential in [None, Some("__Host-erpx-product=bogus")] {
            let (status, payload) = get(
                &router,
                "app-a",
                credential,
                &[("x-erpx-context-company", "company-a")],
            )
            .await;
            assert_eq!(status, StatusCode::UNAUTHORIZED, "{payload}");
            assert_eq!(payload["error"]["code"], "UNAUTHENTICATED");
            assert!(payload.get("data").is_none(), "{payload}");
        }

        clock
            .0
            .store(now + 7_200_000, std::sync::atomic::Ordering::SeqCst);
        let (status, payload) = get(
            &router,
            "app-a",
            Some(&cookie),
            &[("x-erpx-context-company", "company-a")],
        )
        .await;
        assert_eq!(status, StatusCode::CONFLICT, "{payload}");
        assert_eq!(payload["error"]["code"], "WORK_ROLE_UNAVAILABLE");
        assert!(payload.get("data").is_none(), "{payload}");
    })
    .await;
}
