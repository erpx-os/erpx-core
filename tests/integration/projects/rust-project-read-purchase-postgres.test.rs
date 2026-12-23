//!
#![allow(dead_code)]
#[path = "../../support/rust-effective-authority.rs"]
mod authority;
#[path = "../../support/rust-postgres.rs"]
mod fixture;

use axum::{
    body::{Body, to_bytes},
    http::{HeaderValue, Request, StatusCode},
};
use erpx_commercial_server::public::purchases::{
    PackageEnforcementMode, current_package_catalogue,
};
use erpx_identity_access_server::public::effective_authority::HoldingWorkAuthorizer;
use erpx_platform_composition::business_http::BusinessScopeSlugs;
use erpx_platform_composition::finance_journal_detail_http::FinanceJournalReadScopeHeaders;
use erpx_platform_composition::project_members::ProjectMemberBackend;
use erpx_platform_composition::project_read::ProjectReadBackend;
use erpx_platform_runtime_server::public::http_support::Router;
use erpx_platform_runtime_server::public::postgres::DatabasePool;
use erpx_platform_shared_server::public::{CompanyId, HoldingId};
use erpx_projects_server::public::project_members_http::{
    ProjectMemberHttpTarget, project_members_router,
};
use erpx_projects_server::public::project_read_http::{
    ProjectReadHttpBackend, ProjectReadHttpTarget, projects_read_router,
};
use std::collections::BTreeSet;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use tower::ServiceExt;

const HOST: &str = "acme.example.test";
const SLUG: &str = "acme";
const LIST_PATH: &str = "/api/v1/holdings/acme/projects";
const DETAIL_PATH: &str = "/api/v1/holdings/acme/projects/project-owned";
const MILESTONES_PATH: &str = "/api/v1/holdings/acme/projects/project-owned/milestones";
const MEMBERS_PATH: &str = "/api/v1/holdings/acme/projects/project-owned/members";
const FOREIGN_DETAIL_PATH: &str = "/api/v1/holdings/acme/projects/project-foreign";
const FOREIGN_MILESTONES_PATH: &str =
    "/api/v1/holdings/acme/projects/project-foreign/milestones";
const FOREIGN_MEMBERS_PATH: &str = "/api/v1/holdings/acme/projects/project-foreign/members";
const COOKIE: &str = "__Host-erpx-product=aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";

fn admin_configured() -> bool {
    if std::env::var_os("ERPX_TEST_ADMIN_URL").is_none() {
        eprintln!("SKIP projects S3 purchase proof: ERPX_TEST_ADMIN_URL unset");
        false
    } else {
        true
    }
}

fn backend(
    pool: &DatabasePool,
    authorizer: Arc<HoldingWorkAuthorizer>,
    clock: Arc<authority::MutableClock>,
    mode: PackageEnforcementMode,
) -> Arc<dyn ProjectReadHttpBackend> {
    Arc::new(ProjectReadBackend::new(
        pool.clone(),
        clock,
        HoldingId::new("h001").unwrap(),
        Arc::new(current_package_catalogue().unwrap()),
        mode,
        Arc::new(authority::policy()),
        Arc::new(FinanceJournalReadScopeHeaders) as Arc<dyn BusinessScopeSlugs>,
        authorizer,
        CompanyId::new("company").unwrap(),
    ))
}

fn router(
    pool: &DatabasePool,
    authorizer: Arc<HoldingWorkAuthorizer>,
    clock: Arc<authority::MutableClock>,
    mode: PackageEnforcementMode,
) -> Router {
    projects_read_router(vec![ProjectReadHttpTarget {
        host: HOST.to_owned(),
        holding_slug: SLUG.to_owned(),
        origin: format!("https://{HOST}"),
        backend: backend(pool, authorizer, clock, mode),
    }])
    .unwrap()
}

fn members_router(
    pool: &DatabasePool,
    authorizer: Arc<HoldingWorkAuthorizer>,
    clock: Arc<authority::MutableClock>,
    mode: PackageEnforcementMode,
) -> Router {
    let backend = ProjectMemberBackend::new(
        pool.clone(),
        Arc::new(authority::policy()),
        Arc::new(FinanceJournalReadScopeHeaders) as Arc<dyn BusinessScopeSlugs>,
        authorizer,
        HoldingId::new("h001").unwrap(),
        Arc::new(BTreeSet::from([CompanyId::new("company").unwrap()])),
    )
    .with_purchase_gate(
        Arc::new(current_package_catalogue().unwrap()),
        mode,
        clock,
    );
    project_members_router(vec![ProjectMemberHttpTarget {
        host: HOST.to_owned(),
        holding_slug: SLUG.to_owned(),
        origin: format!("https://{HOST}"),
        backend: Arc::new(backend),
    }])
    .unwrap()
}

fn get_with(path: &str, headers: &[(&str, &str)]) -> Request<Body> {
    let mut builder = Request::builder().method("GET").uri(path);
    for (name, value) in headers {
        builder = builder.header(*name, *value);
    }
    builder.body(Body::empty()).unwrap()
}

async fn call_with(
    app: &Router,
    path: &str,
    headers: &[(&str, &str)],
) -> (StatusCode, serde_json::Value) {
    let response = app
        .clone()
        .oneshot(get_with(path, headers))
        .await
        .unwrap();
    let status = response.status();
    let bytes = to_bytes(response.into_body(), 1_048_576).await.unwrap();
    (status, serde_json::from_slice(&bytes).unwrap())
}

fn authorized_headers() -> Vec<(&'static str, String)> {
    vec![
        ("host", HOST.to_owned()),
        ("cookie", COOKIE.to_owned()),
        ("x-erpx-context-company", "company".to_owned()),
        ("x-erpx-context-assignment", "grant".to_owned()),
        ("x-erpx-context-revision", "7".to_owned()),
        ("x-erpx-context-assignment-version", "3".to_owned()),
    ]
}

fn header_refs<'a>(headers: &'a [(&'static str, String)]) -> Vec<(&'a str, &'a str)> {
    headers
        .iter()
        .map(|(name, value)| (*name, value.as_str()))
        .collect()
}

async fn setup(control: &DatabasePool, pool: &DatabasePool) {
    sqlx::query(
        "UPDATE session SET token='6d52e312a2f6d8cbaa8ab6209f32a7db4929e0e5ca57d2ba8ca91bf586283319' WHERE id='session'",
    )
    .execute(control.raw())
    .await
    .unwrap();
    sqlx::query(
        "UPDATE session SET \"expiresAt\"=to_timestamp(($1::bigint)::double precision/1000)::text WHERE id IN ('parent','session')",
    )
    .bind(authority::NOW + 7_200_000)
    .execute(control.raw())
    .await
    .unwrap();
    sqlx::query("UPDATE sso_session_bindings SET absolute_expires_at=$1 WHERE session_id IN ('parent','session')")
        .bind(authority::NOW + 7_200_000)
        .execute(control.raw())
        .await
        .unwrap();
    sqlx::raw_sql(
        "INSERT INTO iam_role_revisions(company_id,role_id,revision,permissions_json,grantable_json,scopes_json,created_by,created_at) VALUES \
         ('*','custom_native_authority',2,'[\"records.read\",\"finance.read\",\"finance.write\",\"module.finance.read\",\"module.projects.read\"]','[]','[\"holding\",\"branch\",\"department\"]','fixture',0);\
         UPDATE iam_roles SET published_revision=2 WHERE company_id='*' AND id='custom_native_authority';",
    )
    .execute(pool.raw())
    .await
    .unwrap();
    sqlx::query("UPDATE assignments SET modules_json='[\"finance\",\"projects\"]' WHERE id='grant'")
        .execute(pool.raw())
        .await
        .unwrap();
    sqlx::raw_sql(
        "INSERT INTO staff_projects(id,company_id,branch_id,department_id,title,description,owner_user_id,version,created_at,updated_at,lifecycle_status) VALUES \
         ('project-owned','company','branch','department','Owned project','Bounded project source','user',4,10,10,'active');\
         INSERT INTO staff_project_milestones(id,company_id,project_id,title,description,due_at,owner_user_id,state,version,created_by,completed_at,created_at,updated_at,parent_milestone_id,ordinal_position) VALUES \
         ('m-root','company','project-owned','Programme','Root package',2000,'user','planned',1,'user',NULL,10,10,NULL,0),\
         ('m-child','company','project-owned','Delivery','Child package',1000,'user','planned',1,'user',NULL,10,10,'m-root',1);",
    )
    .execute(pool.raw())
    .await
    .unwrap();
}

async fn grant_projects(pool: &DatabasePool) {
    let starts = authority::NOW - 1000;
    let ends = authority::NOW + 100_000;
    let mut tx = pool.raw().begin().await.unwrap();
    sqlx::query(
        "INSERT INTO company_package_grants(company_id,package_id,package_version,state,starts_at,ends_at,version,reason,evidence,updated_at) \
         VALUES('company','projects',1,'active',$1,$2,1,'S3 proof grant','S3 proof evidence',$1)",
    )
    .bind(starts)
    .bind(ends)
    .execute(&mut *tx)
    .await
    .unwrap();
    let after = serde_json::json!({
        "companyId": "company",
        "packageId": "projects",
        "packageVersion": 1,
        "state": "active",
        "startsAt": starts,
        "endsAt": ends,
        "version": 1,
        "reason": "S3 proof grant",
        "evidence": "S3 proof evidence"
    });
    sqlx::query(
        "INSERT INTO company_package_grant_events(id,company_id,package_id,actor_id,request_hash,before_json,after_json,created_at) \
         VALUES('evt-projects-1','company','projects','fixture','test',NULL,$1,0)",
    )
    .bind(after)
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
}

async fn seed_members(pool: &DatabasePool) {
    sqlx::query(
        "INSERT INTO staff_project_members(project_id,user_id,added_by,created_at) VALUES \
         ('project-owned','member-user','user',10),('project-owned','user','user',11)",
    )
    .execute(pool.raw())
    .await
    .unwrap();
}

async fn seed_foreign(pool: &DatabasePool) {
    sqlx::raw_sql(
        "INSERT INTO staff_projects(id,company_id,branch_id,department_id,title,description,owner_user_id,version,created_at,updated_at,lifecycle_status) VALUES \
         ('project-foreign','other-company','branch','department','Foreign project','Foreign bounded project source','user',4,10,10,'active');\
         INSERT INTO staff_project_milestones(id,company_id,project_id,title,description,due_at,owner_user_id,state,version,created_by,completed_at,created_at,updated_at,parent_milestone_id,ordinal_position) VALUES \
         ('m-foreign','other-company','project-foreign','Foreign milestone','Foreign milestone source',2000,'user','planned',1,'user',NULL,10,10,NULL,0);\
         INSERT INTO staff_project_members(project_id,user_id,added_by,created_at) VALUES \
         ('project-foreign','user','user',10);",
    )
    .execute(pool.raw())
    .await
    .unwrap();
}

async fn foreign_state(pool: &DatabasePool) -> (String, String, i64, i64, i64) {
    let title: String =
        sqlx::query_scalar("SELECT title FROM staff_projects WHERE id='project-foreign'")
            .fetch_one(pool.raw())
            .await
            .unwrap();
    let company: String =
        sqlx::query_scalar("SELECT company_id FROM staff_projects WHERE id='project-foreign'")
            .fetch_one(pool.raw())
            .await
            .unwrap();
    let version: i64 =
        sqlx::query_scalar("SELECT version FROM staff_projects WHERE id='project-foreign'")
            .fetch_one(pool.raw())
            .await
            .unwrap();
    let milestones: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM staff_project_milestones WHERE project_id='project-foreign'",
    )
    .fetch_one(pool.raw())
    .await
    .unwrap();
    let members: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM staff_project_members WHERE project_id='project-foreign'",
    )
    .fetch_one(pool.raw())
    .await
    .unwrap();
    (title, company, version, milestones, members)
}

fn assert_no_payload(body: &serde_json::Value) {
    assert!(
        body.get("data").is_none(),
        "refusal must carry no payload: {body}"
    );
    let wire = body.to_string();
    assert!(
        !wire.contains("Owned project") && !wire.contains("project-owned"),
        "refusal must not leak project facts: {wire}"
    );
}

fn assert_unauthenticated(status: StatusCode, body: &serde_json::Value) {
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    assert_eq!(body["error"]["code"], "UNAUTHENTICATED");
    assert_eq!(body["error"]["message"], "Sign in to continue.");
    assert_no_payload(body);
}

fn assert_scope_required(status: StatusCode, body: &serde_json::Value) {
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert_eq!(body["error"]["code"], "PROJECTS_SCOPE_REQUIRED");
    assert_no_payload(body);
}

#[tokio::test]
async fn authorized_reads_return_visible_project_in_disabled_mode() {
    if !admin_configured() {
        return;
    }
    fixture::with_database(2, |control| async move {
        fixture::with_database(3, move |holding| async move {
            let (authorizer, clock) = authority::setup(&control, &holding).await;
            setup(&control, &holding).await;
            let app = router(
                &holding,
                authorizer,
                clock,
                PackageEnforcementMode::Disabled,
            );
            let authorized = authorized_headers();
            let headers = header_refs(&authorized);
            for path in [LIST_PATH, DETAIL_PATH, MILESTONES_PATH] {
                let (status, body) = call_with(&app, path, &headers).await;
                assert_eq!(status, StatusCode::OK, "{path}: {body}");
                let wire = body.to_string();
                assert!(wire.contains("project-owned"), "{path}: {body}");
            }
            let mut spoofed = authorized_headers();
            spoofed.push(("x-erpx-context-user", "other".to_owned()));
            let spoofed_refs = header_refs(&spoofed);
            let (status, body) = call_with(&app, DETAIL_PATH, &spoofed_refs).await;
            assert_eq!(status, StatusCode::OK, "{body}");
            assert!(body.to_string().contains("project-owned"), "{body}");
        })
        .await;
    })
    .await;
}

#[tokio::test]
async fn authorized_enforced_granted_reads_return_project() {
    if !admin_configured() {
        return;
    }
    fixture::with_database(2, |control| async move {
        fixture::with_database(3, move |holding| async move {
            let (authorizer, clock) = authority::setup(&control, &holding).await;
            setup(&control, &holding).await;
            grant_projects(&holding).await;
            let app = router(
                &holding,
                authorizer,
                clock,
                PackageEnforcementMode::Enforced,
            );
            let authorized = authorized_headers();
            let headers = header_refs(&authorized);
            for path in [LIST_PATH, DETAIL_PATH, MILESTONES_PATH] {
                let (status, body) = call_with(&app, path, &headers).await;
                assert_eq!(status, StatusCode::OK, "{path}: {body}");
                assert!(body.to_string().contains("project-owned"), "{path}: {body}");
            }
        })
        .await;
    })
    .await;
}

#[tokio::test]
async fn authorized_enforced_without_grant_refuses_purchase() {
    if !admin_configured() {
        return;
    }
    fixture::with_database(2, |control| async move {
        fixture::with_database(3, move |holding| async move {
            let (authorizer, clock) = authority::setup(&control, &holding).await;
            setup(&control, &holding).await;
            let app = router(
                &holding,
                authorizer,
                clock,
                PackageEnforcementMode::Enforced,
            );
            let authorized = authorized_headers();
            let headers = header_refs(&authorized);
            for path in [LIST_PATH, DETAIL_PATH, MILESTONES_PATH] {
                let (status, body) = call_with(&app, path, &headers).await;
                assert_eq!(status, StatusCode::FORBIDDEN, "{path}: {body}");
                assert_eq!(body["error"]["code"], "PACKAGE_REQUIRED");
                assert_no_payload(&body);
            }
        })
        .await;
    })
    .await;
}

#[tokio::test]
async fn spoofed_headers_without_session_refuse_all_routes() {
    if !admin_configured() {
        return;
    }
    fixture::with_database(2, |control| async move {
        fixture::with_database(3, move |holding| async move {
            let (authorizer, clock) = authority::setup(&control, &holding).await;
            setup(&control, &holding).await;
            grant_projects(&holding).await;
            let app = router(
                &holding,
                authorizer,
                clock,
                PackageEnforcementMode::Enforced,
            );
            let spoofed_owner: &[(&str, &str)] = &[
                ("host", HOST),
                ("x-erpx-context-company", "company"),
                ("x-erpx-context-user", "user"),
            ];
            let spoofed_other: &[(&str, &str)] = &[
                ("host", HOST),
                ("x-erpx-context-company", "other-company"),
                ("x-erpx-context-user", "other"),
            ];
            for headers in [spoofed_owner, spoofed_other] {
                for path in [LIST_PATH, DETAIL_PATH, MILESTONES_PATH] {
                    let (status, body) = call_with(&app, path, headers).await;
                    assert_scope_required(status, &body);
                }
            }
        })
        .await;
    })
    .await;
}

#[tokio::test]
async fn no_session_shapes_refuse_without_payload() {
    if !admin_configured() {
        return;
    }
    fixture::with_database(2, |control| async move {
        fixture::with_database(3, move |holding| async move {
            let (authorizer, clock) = authority::setup(&control, &holding).await;
            setup(&control, &holding).await;
            let app = router(
                &holding,
                authorizer,
                clock,
                PackageEnforcementMode::Disabled,
            );

            let host_only: &[(&str, &str)] = &[("host", HOST)];
            for path in [LIST_PATH, DETAIL_PATH, MILESTONES_PATH] {
                let (status, body) = call_with(&app, path, host_only).await;
                assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{path}: {body}");
                assert_eq!(body["error"]["code"], "PROJECTS_REQUEST_INVALID");
                assert_no_payload(&body);
            }

            let mut no_cookie = authorized_headers();
            no_cookie.retain(|(name, _)| *name != "cookie");
            let no_cookie_refs = header_refs(&no_cookie);
            let mut forged_value = authorized_headers();
            for (name, value) in &mut forged_value {
                if *name == "cookie" {
                    *value = format!("__Host-erpx-product={}", "f".repeat(64));
                }
            }
            let forged_refs = header_refs(&forged_value);
            let forged_name: &[(&str, &str)] = &[
                ("host", HOST),
                ("cookie", "session=forged"),
                ("x-erpx-context-company", "company"),
                ("x-erpx-context-assignment", "grant"),
                ("x-erpx-context-revision", "7"),
                ("x-erpx-context-assignment-version", "3"),
            ];
            for headers in [&no_cookie_refs, &forged_refs] {
                for path in [LIST_PATH, DETAIL_PATH, MILESTONES_PATH] {
                    let (status, body) = call_with(&app, path, headers).await;
                    assert_unauthenticated(status, &body);
                }
            }
            for path in [LIST_PATH, DETAIL_PATH, MILESTONES_PATH] {
                let (status, body) = call_with(&app, path, forged_name).await;
                assert_unauthenticated(status, &body);
            }
        })
        .await;
    })
    .await;
}

#[tokio::test]
async fn mismatched_company_and_stale_selection_refuse_despite_valid_session() {
    if !admin_configured() {
        return;
    }
    fixture::with_database(2, |control| async move {
        fixture::with_database(3, move |holding| async move {
            let (authorizer, clock) = authority::setup(&control, &holding).await;
            setup(&control, &holding).await;
            let app = router(
                &holding,
                authorizer.clone(),
                clock.clone(),
                PackageEnforcementMode::Disabled,
            );

            let mut wrong_company = authorized_headers();
            for (name, value) in &mut wrong_company {
                if *name == "x-erpx-context-company" {
                    *value = "other-company".to_owned();
                }
            }
            let wrong_company_refs = header_refs(&wrong_company);
            for path in [LIST_PATH, DETAIL_PATH, MILESTONES_PATH] {
                let (status, body) = call_with(&app, path, &wrong_company_refs).await;
                assert_scope_required(status, &body);
            }

            let mut stale = authorized_headers();
            for (name, value) in &mut stale {
                if *name == "x-erpx-context-revision" {
                    *value = "6".to_owned();
                }
            }
            let stale_refs = header_refs(&stale);
            for path in [LIST_PATH, DETAIL_PATH, MILESTONES_PATH] {
                let (status, body) = call_with(&app, path, &stale_refs).await;
                assert_eq!(body["error"]["code"], "WORK_CONTEXT_CHANGED", "{path}: {body}");
                assert_no_payload(&body);
                assert_ne!(status, StatusCode::OK, "{path}: {body}");
            }

            clock.0.store(authority::NOW + 3_600_000, Ordering::SeqCst);
            let expired = authorized_headers();
            let expired_refs = header_refs(&expired);
            for path in [LIST_PATH, DETAIL_PATH, MILESTONES_PATH] {
                let (status, body) = call_with(&app, path, &expired_refs).await;
                assert_eq!(body["error"]["code"], "WORK_ROLE_UNAVAILABLE", "{path}: {body}");
                assert_no_payload(&body);
                assert_ne!(status, StatusCode::OK, "{path}: {body}");
            }
        })
        .await;
    })
    .await;
}

#[tokio::test]
async fn authorized_members_enforced_without_grant_refuses_purchase() {
    if !admin_configured() {
        return;
    }
    fixture::with_database(2, |control| async move {
        fixture::with_database(3, move |holding| async move {
            let (authorizer, clock) = authority::setup(&control, &holding).await;
            setup(&control, &holding).await;
            seed_members(&holding).await;
            let app = members_router(
                &holding,
                authorizer,
                clock,
                PackageEnforcementMode::Enforced,
            );
            let authorized = authorized_headers();
            let headers = header_refs(&authorized);
            let (status, body) = call_with(&app, MEMBERS_PATH, &headers).await;
            assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
            assert_eq!(body["error"]["code"], "PACKAGE_REQUIRED");
            assert_no_payload(&body);
            assert!(!body.to_string().contains("member-user"), "{body}");
        })
        .await;
    })
    .await;
}

#[tokio::test]
async fn authorized_members_return_roster_in_disabled_mode() {
    if !admin_configured() {
        return;
    }
    fixture::with_database(2, |control| async move {
        fixture::with_database(3, move |holding| async move {
            let (authorizer, clock) = authority::setup(&control, &holding).await;
            setup(&control, &holding).await;
            seed_members(&holding).await;
            let app = members_router(
                &holding,
                authorizer,
                clock,
                PackageEnforcementMode::Disabled,
            );
            let authorized = authorized_headers();
            let headers = header_refs(&authorized);
            let (status, body) = call_with(&app, MEMBERS_PATH, &headers).await;
            assert_eq!(status, StatusCode::OK, "{body}");
            assert!(body.to_string().contains("member-user"), "{body}");
        })
        .await;
    })
    .await;
}

#[tokio::test]
async fn authorized_members_return_roster_in_enforced_granted_mode() {
    if !admin_configured() {
        return;
    }
    fixture::with_database(2, |control| async move {
        fixture::with_database(3, move |holding| async move {
            let (authorizer, clock) = authority::setup(&control, &holding).await;
            setup(&control, &holding).await;
            seed_members(&holding).await;
            grant_projects(&holding).await;
            let app = members_router(
                &holding,
                authorizer,
                clock,
                PackageEnforcementMode::Enforced,
            );
            let authorized = authorized_headers();
            let headers = header_refs(&authorized);
            let (status, body) = call_with(&app, MEMBERS_PATH, &headers).await;
            assert_eq!(status, StatusCode::OK, "{body}");
            assert!(body.to_string().contains("member-user"), "{body}");
        })
        .await;
    })
    .await;
}

#[tokio::test]
async fn shadow_mode_without_session_refuses_reads() {
    if !admin_configured() {
        return;
    }
    fixture::with_database(2, |control| async move {
        fixture::with_database(3, move |holding| async move {
            let (authorizer, clock) = authority::setup(&control, &holding).await;
            setup(&control, &holding).await;
            let app = router(
                &holding,
                authorizer,
                clock,
                PackageEnforcementMode::Shadow,
            );
            let mut no_cookie = authorized_headers();
            no_cookie.retain(|(name, _)| *name != "cookie");
            let no_cookie_refs = header_refs(&no_cookie);
            for path in [LIST_PATH, DETAIL_PATH, MILESTONES_PATH] {
                let (status, body) = call_with(&app, path, &no_cookie_refs).await;
                assert_unauthenticated(status, &body);
            }
            let authorized = authorized_headers();
            let headers = header_refs(&authorized);
            let (status, body) = call_with(&app, DETAIL_PATH, &headers).await;
            assert_eq!(status, StatusCode::OK, "{body}");
            assert!(body.to_string().contains("project-owned"), "{body}");
        })
        .await;
    })
    .await;
}

#[tokio::test]
async fn malformed_and_duplicate_selection_headers_refuse_despite_valid_session() {
    if !admin_configured() {
        return;
    }
    fixture::with_database(2, |control| async move {
        fixture::with_database(3, move |holding| async move {
            let (authorizer, clock) = authority::setup(&control, &holding).await;
            setup(&control, &holding).await;
            let app = router(
                &holding,
                authorizer,
                clock,
                PackageEnforcementMode::Disabled,
            );

            let mut duplicate_revision = authorized_headers();
            duplicate_revision.push(("x-erpx-context-revision", "7".to_owned()));
            let duplicate_refs = header_refs(&duplicate_revision);
            let (status, body) = call_with(&app, DETAIL_PATH, &duplicate_refs).await;
            assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
            assert_eq!(body["error"]["code"], "AMBIGUOUS_REQUEST_AUTHORITY");
            assert_no_payload(&body);

            let mut malformed_revision = authorized_headers();
            for (name, value) in &mut malformed_revision {
                if *name == "x-erpx-context-revision" {
                    *value = "x".to_owned();
                }
            }
            let malformed_refs = header_refs(&malformed_revision);
            let (status, body) = call_with(&app, DETAIL_PATH, &malformed_refs).await;
            assert_scope_required(status, &body);

            let mut duplicate_cookie = authorized_headers();
            duplicate_cookie.push(("cookie", COOKIE.to_owned()));
            let duplicate_cookie_refs = header_refs(&duplicate_cookie);
            let (status, body) = call_with(&app, DETAIL_PATH, &duplicate_cookie_refs).await;
            assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
            assert_eq!(body["error"]["code"], "AMBIGUOUS_COOKIE_HEADER");
            assert_no_payload(&body);

            let request = Request::builder()
                .method("GET")
                .uri(DETAIL_PATH)
                .header("host", HOST)
                .header("cookie", COOKIE)
                .header("x-erpx-context-company", "company")
                .header("x-erpx-context-assignment", "grant")
                .header(
                    "x-erpx-context-revision",
                    HeaderValue::from_bytes(&[0xff]).unwrap(),
                )
                .header("x-erpx-context-assignment-version", "3")
                .body(Body::empty())
                .unwrap();
            let response = app.clone().oneshot(request).await.unwrap();
            let status = response.status();
            let bytes = to_bytes(response.into_body(), 1_048_576).await.unwrap();
            let body: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
            assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
            assert_eq!(body["error"]["code"], "INVALID_REQUEST_HEADER");
            assert_no_payload(&body);
        })
        .await;
    })
    .await;
}

#[tokio::test]
async fn foreign_company_project_reads_refuse_without_leak_or_mutation() {
    if !admin_configured() {
        return;
    }
    fixture::with_database(2, |control| async move {
        fixture::with_database(3, move |holding| async move {
            let (authorizer, clock) = authority::setup(&control, &holding).await;
            setup(&control, &holding).await;
            seed_foreign(&holding).await;
            let app = router(
                &holding,
                authorizer.clone(),
                clock.clone(),
                PackageEnforcementMode::Disabled,
            );
            let members = members_router(
                &holding,
                authorizer,
                clock,
                PackageEnforcementMode::Disabled,
            );
            let authorized = authorized_headers();
            let headers = header_refs(&authorized);
            let before = foreign_state(&holding).await;

            let (status, body) = call_with(&app, LIST_PATH, &headers).await;
            assert_eq!(status, StatusCode::OK, "{body}");
            let wire = body.to_string();
            assert!(wire.contains("project-owned"), "{body}");
            assert!(
                !wire.contains("project-foreign")
                    && !wire.contains("Foreign project")
                    && !wire.contains("other-company"),
                "list must exclude foreign rows: {body}"
            );
            assert_eq!(body["data"].as_array().map(|rows| rows.len()), Some(1));

            for path in [FOREIGN_DETAIL_PATH, FOREIGN_MILESTONES_PATH] {
                let (status, body) = call_with(&app, path, &headers).await;
                assert_eq!(status, StatusCode::NOT_FOUND, "{path}: {body}");
                assert_eq!(body["error"]["code"], "PROJECT_NOT_FOUND", "{path}: {body}");
                assert_no_payload(&body);
                let wire = body.to_string();
                assert!(
                    !wire.contains("Foreign")
                        && !wire.contains("project-foreign")
                        && !wire.contains("other-company"),
                    "{path} must not leak foreign facts: {body}"
                );
            }

            let (status, body) = call_with(&members, FOREIGN_MEMBERS_PATH, &headers).await;
            assert_eq!(status, StatusCode::NOT_FOUND, "{body}");
            assert_eq!(body["error"]["code"], "PROJECT_NOT_FOUND", "{body}");
            assert_no_payload(&body);
            assert!(
                !body.to_string().contains("\"user_id\":\"user\""),
                "members must not leak foreign roster: {body}"
            );

            let (status, body) = call_with(&app, DETAIL_PATH, &headers).await;
            assert_eq!(status, StatusCode::OK, "{body}");
            assert!(body.to_string().contains("project-owned"), "{body}");

            assert_eq!(foreign_state(&holding).await, before);
        })
        .await;
    })
    .await;
}
