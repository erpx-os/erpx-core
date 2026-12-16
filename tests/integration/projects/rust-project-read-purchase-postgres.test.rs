//! OC252 S3 integration proof: the composition `ProjectReadBackend` gate
//! (`projects.wbs` retained history, mode-aware) in front of the exact-path
//! list / detail / milestones reads.
//!
//! Matrix on a leased Holding database seeded with one visible owned
//! project (no purchase grant unless a test says so):
//! - Enforced + denied: every route is 403 `PACKAGE_REQUIRED`, exact TS
//!   message, and no `data` payload (no project row leaks).
//! - Enforced + granted (`projects` package active): every route is 200.
//! - Shadow + denied: pass-through 200 (shadow never refuses).
//! - Disabled + denied: pass-through 200 (gate untouched).
//!
//! These tests exercise the real backend gate over HTTP
//! (`projects_read_router`). They do not prove the S1 WBS route
//! (`ProjectsService`, behind HoldingWorkAuthorizer session admission) or
//! the lane-27 visible reads; the retained TS gate in `staff-projects.ts`
//! stays until the lead accepts this proof.
#![allow(dead_code)]
#[path = "../../support/rust-postgres.rs"]
mod fixture;

use axum::{
    body::{Body, to_bytes},
    http::{Request, StatusCode},
};
use erpx_commercial_server::public::purchases::{
    PackageEnforcementMode, current_package_catalogue,
};
use erpx_platform_composition::project_read::ProjectReadBackend;
use erpx_platform_runtime_server::public::http_support::Router;
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, MigrationTrack, load_migrations, migrate_database,
};
use erpx_platform_shared_server::public::{Clock, HoldingId, TimestampMillis};
use erpx_projects_server::public::project_read_http::{
    ProjectReadHttpBackend, ProjectReadHttpTarget, projects_read_router,
};
use std::sync::Arc;
use tower::ServiceExt;

const NOW: i64 = 1000;
const HOST: &str = "acme.jesadakorn.com";
const SLUG: &str = "acme";
const LIST_PATH: &str = "/api/v1/holdings/acme/projects";
const DETAIL_PATH: &str = "/api/v1/holdings/acme/projects/project-owned";
const MILESTONES_PATH: &str = "/api/v1/holdings/acme/projects/project-owned/milestones";
const PACKAGE_REQUIRED_MESSAGE: &str =
    "This Project work requires its purchased capability or retained history.";

/// The leased-DB fixture panics without an admin URL; proof tests must
/// instead skip cleanly so compile-only CI stays green. Returns false when
/// the caller should stop.
fn admin_configured() -> bool {
    if std::env::var_os("ERPX_TEST_ADMIN_URL").is_none() {
        eprintln!("SKIP projects S3 purchase proof: ERPX_TEST_ADMIN_URL unset");
        false
    } else {
        true
    }
}

struct FixedClock;

impl Clock for FixedClock {
    fn now(&self) -> TimestampMillis {
        TimestampMillis::new(NOW)
    }
}

fn backend(pool: &DatabasePool, mode: PackageEnforcementMode) -> Arc<dyn ProjectReadHttpBackend> {
    Arc::new(ProjectReadBackend::new(
        pool.clone(),
        Arc::new(FixedClock),
        HoldingId::new("holding").unwrap(),
        Arc::new(current_package_catalogue().unwrap()),
        mode,
    ))
}

fn router(pool: &DatabasePool, mode: PackageEnforcementMode) -> Router {
    projects_read_router(vec![ProjectReadHttpTarget {
        host: HOST.to_owned(),
        holding_slug: SLUG.to_owned(),
        origin: format!("https://{HOST}"),
        backend: backend(pool, mode),
    }])
    .unwrap()
}

fn get(path: &str) -> Request<Body> {
    Request::builder()
        .method("GET")
        .uri(path)
        .header("host", HOST)
        .header("x-erpx-context-company", "company")
        .header("x-erpx-context-user", "owner")
        .body(Body::empty())
        .unwrap()
}

async fn call(app: &Router, path: &str) -> (StatusCode, serde_json::Value) {
    let response = app.clone().oneshot(get(path)).await.unwrap();
    let status = response.status();
    let bytes = to_bytes(response.into_body(), 1_048_576).await.unwrap();
    (status, serde_json::from_slice(&bytes).unwrap())
}

async fn setup(pool: &DatabasePool) {
    let root =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../migrations/postgres");
    let files = load_migrations(root, MigrationTrack::HoldingWrite)
        .await
        .unwrap();
    migrate_database(pool, MigrationTrack::HoldingWrite, &files)
        .await
        .unwrap();
    sqlx::raw_sql(
        "INSERT INTO iam_members(company_id,user_id,principal_id,person_id,status) VALUES \
         ('company','owner','principal-owner','person-owner','active');\
          INSERT INTO hr_people(id,user_id,company_id,legal_name,country_code,created_by,created_at,updated_at) VALUES \
          ('person-owner','owner','company','Project Owner','TH','fixture',10,10);\
         INSERT INTO staff_projects(id,company_id,branch_id,department_id,title,description,owner_user_id,version,created_at,updated_at,lifecycle_status) VALUES \
         ('project-owned','company','branch','department','Owned project','Bounded project source','owner',4,10,10,'active');\
         INSERT INTO staff_project_milestones(id,company_id,project_id,title,description,due_at,owner_user_id,state,version,created_by,completed_at,created_at,updated_at,parent_milestone_id,ordinal_position) VALUES \
         ('m-root','company','project-owned','Programme','Root package',2000,'owner','planned',1,'owner',NULL,10,10,NULL,0),\
         ('m-child','company','project-owned','Delivery','Child package',1000,'owner','planned',1,'owner',NULL,10,10,'m-root',1);",
    )
    .execute(pool.raw())
    .await
    .unwrap();
}

/// Active `projects` package grant covering `NOW`; its catalogue entry
/// carries `projects.wbs`, so History inspection permits. Denied cases
/// simply seed no grant rows.
async fn grant_projects(pool: &DatabasePool) {
    sqlx::query(
        "INSERT INTO company_package_grants(company_id,package_id,package_version,state,starts_at,ends_at,version,reason,evidence,updated_at) \
         VALUES('company','projects',1,'active',0,3000,1,'S3 proof grant','S3 proof evidence',1000)",
    )
    .execute(pool.raw())
    .await
    .unwrap();
}

fn assert_package_required(status: StatusCode, body: &serde_json::Value) {
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert_eq!(body["error"]["code"], "PACKAGE_REQUIRED");
    assert_eq!(body["error"]["message"], PACKAGE_REQUIRED_MESSAGE);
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

#[tokio::test]
async fn enforced_without_projects_history_refuses_list_detail_and_milestones_403() {
    if !admin_configured() {
        return;
    }
    fixture::with_database(2, |pool| async move {
        setup(&pool).await;
        let app = router(&pool, PackageEnforcementMode::Enforced);
        for path in [LIST_PATH, DETAIL_PATH, MILESTONES_PATH] {
            let (status, body) = call(&app, path).await;
            assert_package_required(status, &body);
        }
    })
    .await;
}

#[tokio::test]
async fn enforced_with_projects_grant_allows_list_detail_and_milestones() {
    if !admin_configured() {
        return;
    }
    fixture::with_database(2, |pool| async move {
        setup(&pool).await;
        grant_projects(&pool).await;
        let app = router(&pool, PackageEnforcementMode::Enforced);

        let (status, body) = call(&app, LIST_PATH).await;
        assert_eq!(status, StatusCode::OK);
        let ids: Vec<&str> = body["data"]
            .as_array()
            .unwrap()
            .iter()
            .map(|row| row["id"].as_str().unwrap())
            .collect();
        assert_eq!(ids, vec!["project-owned"]);

        let (status, body) = call(&app, DETAIL_PATH).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(body["data"]["id"], "project-owned");
        assert_eq!(body["data"]["title"], "Owned project");

        let (status, body) = call(&app, MILESTONES_PATH).await;
        assert_eq!(status, StatusCode::OK);
        let ids: Vec<&str> = body["data"]
            .as_array()
            .unwrap()
            .iter()
            .map(|row| row["id"].as_str().unwrap())
            .collect();
        assert!(
            ids.contains(&"m-root") && ids.contains(&"m-child"),
            "{ids:?}"
        );
    })
    .await;
}

#[tokio::test]
async fn shadow_without_projects_history_passes_through() {
    if !admin_configured() {
        return;
    }
    fixture::with_database(2, |pool| async move {
        setup(&pool).await;
        let app = router(&pool, PackageEnforcementMode::Shadow);
        for path in [LIST_PATH, DETAIL_PATH, MILESTONES_PATH] {
            let (status, body) = call(&app, path).await;
            assert_eq!(status, StatusCode::OK, "{path}: {body}");
            assert!(body.get("data").is_some(), "{path}: {body}");
        }
    })
    .await;
}

#[tokio::test]
async fn disabled_without_projects_history_passes_through() {
    if !admin_configured() {
        return;
    }
    fixture::with_database(2, |pool| async move {
        setup(&pool).await;
        let app = router(&pool, PackageEnforcementMode::Disabled);
        for path in [LIST_PATH, DETAIL_PATH, MILESTONES_PATH] {
            let (status, body) = call(&app, path).await;
            assert_eq!(status, StatusCode::OK, "{path}: {body}");
            assert!(body.get("data").is_some(), "{path}: {body}");
        }
    })
    .await;
}
