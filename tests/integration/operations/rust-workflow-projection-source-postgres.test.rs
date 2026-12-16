//! Actual Operations Workflow projection source reads over migrated PostgreSQL.
#[path = "../../support/operations/rust-operations-database.rs"]
mod fixture;

use erpx_operations_server::public::native_lane_28::{
    router_for_holdings as lane28_router_for_holdings, Lane28Target,
};
use erpx_operations_server::public::native_task_projection_source::{
    router_for_holdings, TaskProjectionSourceTarget,
};
use erpx_operations_server::public::workflow_projection_source::{
    task_projection_source, TaskProjectionSource,
};
use erpx_platform_runtime_server::public::http_support::{to_bytes, Body, Request, StatusCode};
use erpx_platform_runtime_server::public::postgres::{
    load_migrations, migrate_database, DatabasePool, MigrationTrack,
};
use serde_json::Value;
use sqlx::Connection;
use tower::ServiceExt;

async fn migrate(pool: &DatabasePool) {
    let root =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../migrations/postgres");
    let migrations = load_migrations(&root, MigrationTrack::HoldingWrite)
        .await
        .unwrap();
    migrate_database(pool, MigrationTrack::HoldingWrite, &migrations)
        .await
        .unwrap();
}

#[tokio::test]
async fn task_projection_source_reads_the_current_owner_row_on_the_caller_connection() {
    fixture::with_database(1, |holding| async move {
        migrate(&holding).await;
        let mut connection = holding.raw().acquire().await.unwrap();
        let mut tx = connection.begin().await.unwrap();
        sqlx::query(
            "INSERT INTO staff_tasks(id,company_id,branch_id,department_id,title,creator_user_id,\
             assignee_user_id,due_at,state,version,created_at,updated_at) VALUES\
             ('task-source','company','branch',NULL,'Inspect deliveries','creator','assignee',\
              1790000000000,'in_progress',7,0,0)",
        )
        .execute(&mut *tx)
        .await
        .unwrap();

        // The uncommitted owner row is visible because the read shares the
        // caller's unit; it never opens an independent transaction or snapshot.
        assert_eq!(
            task_projection_source(&mut tx, "task-source")
                .await
                .unwrap(),
            Some(TaskProjectionSource {
                state: "in_progress".into(),
                version: 7,
                company_id: "company".into(),
                branch_id: Some("branch".into()),
                department_id: None,
            })
        );
        assert_eq!(
            task_projection_source(&mut tx, "missing-task")
                .await
                .unwrap(),
            None
        );
        tx.rollback().await.unwrap();

        // Rollback removed the uncommitted fact; the port fabricates no row.
        assert_eq!(
            task_projection_source(&mut connection, "task-source")
                .await
                .unwrap(),
            None
        );
    })
    .await;
}

/// The mounted owner route executes the statement on the Holding pool and
/// returns typed rows. No SQL crosses the boundary and a request for another
/// Host never reaches the pool.
#[tokio::test]
async fn task_projection_source_route_executes_the_owner_statement_on_the_holding_pool() {
    fixture::with_database(1, |holding| async move {
        migrate(&holding).await;
        let mut connection = holding.raw().acquire().await.unwrap();
        sqlx::query(
            "INSERT INTO staff_tasks(id,company_id,branch_id,department_id,title,creator_user_id,\
             assignee_user_id,due_at,state,version,created_at,updated_at) VALUES\
             ('task-source','company','branch',NULL,'Inspect deliveries','creator','assignee',\
              1790000000000,'in_progress',7,0,0)",
        )
        .execute(&mut *connection)
        .await
        .unwrap();
        drop(connection);

        let router = router_for_holdings(vec![(
            TaskProjectionSourceTarget {
                host: "acme.example.test".into(),
                holding_slug: "acme".into(),
            },
            holding.clone(),
        )])
        .unwrap();

        let request = |host: &'static str, id: &'static str| {
            Request::builder()
                .method("POST")
                .uri("/api/v1/holdings/acme/operations/task-projection-source")
                .header("host", host)
                .header("content-type", "application/json")
                .body(Body::from(format!(r#"{{"id":"{id}"}}"#)))
                .unwrap()
        };

        let response = router
            .clone()
            .oneshot(request("acme.example.test", "task-source"))
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        let body: Value =
            serde_json::from_slice(&to_bytes(response.into_body(), 8192).await.unwrap()).unwrap();
        assert_eq!(body["data"]["state"], "in_progress");
        assert_eq!(body["data"]["version"], 7);
        assert_eq!(body["data"]["companyId"], "company");
        assert_eq!(body["data"]["branchId"], "branch");
        assert_eq!(body["data"]["departmentId"], Value::Null);

        let missing = router
            .clone()
            .oneshot(request("acme.example.test", "missing-task"))
            .await
            .unwrap();
        assert_eq!(missing.status(), StatusCode::OK);
        let missing: Value =
            serde_json::from_slice(&to_bytes(missing.into_body(), 8192).await.unwrap()).unwrap();
        assert_eq!(missing["data"], Value::Null);

        let rejected = router
            .oneshot(request("attacker.example.test", "task-source"))
            .await
            .unwrap();
        assert_eq!(rejected.status(), StatusCode::NOT_FOUND);
    })
    .await;
}

/// The route is merged into the already-mounted lane-28 router, so the
/// production mount reaches the owner statement without a composition change.
#[tokio::test]
async fn task_projection_source_is_served_by_the_mounted_lane28_router() {
    fixture::with_database(1, |holding| async move {
        migrate(&holding).await;
        let mut connection = holding.raw().acquire().await.unwrap();
        sqlx::query(
            "INSERT INTO staff_tasks(id,company_id,branch_id,department_id,title,creator_user_id,\
             assignee_user_id,due_at,state,version,created_at,updated_at) VALUES\
             ('task-source','company','branch',NULL,'Inspect deliveries','creator','assignee',\
              1790000000000,'in_progress',7,0,0)",
        )
        .execute(&mut *connection)
        .await
        .unwrap();
        drop(connection);

        let router = lane28_router_for_holdings(vec![(
            Lane28Target {
                host: "acme.example.test".into(),
                holding_slug: "acme".into(),
            },
            holding.clone(),
        )])
        .unwrap();

        let request = Request::builder()
            .method("POST")
            .uri("/api/v1/holdings/acme/operations/task-projection-source")
            .header("host", "acme.example.test")
            .header("content-type", "application/json")
            .body(Body::from(r#"{"id":"task-source"}"#))
            .unwrap();
        let response = router.oneshot(request).await.unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        let body: Value =
            serde_json::from_slice(&to_bytes(response.into_body(), 8192).await.unwrap()).unwrap();
        assert_eq!(body["data"]["state"], "in_progress");
        assert_eq!(body["data"]["version"], 7);
        assert_eq!(body["data"]["companyId"], "company");
        assert_eq!(body["data"]["branchId"], "branch");
        assert_eq!(body["data"]["departmentId"], Value::Null);
    })
    .await;
}
