#![allow(dead_code)]
#[path = "../../../../tests/support/rust-postgres.rs"]
mod fixture;

use erpx_planning_server::public::scenario_workspace_lists::application::{LanePlanRequest, handle_plan};
use erpx_planning_server::public::scenario_workspace_lists::postgres::PgLaneRead;
use erpx_planning_server::public::scenario_workspace_lists::LaneRead;
use erpx_planning_server::public::read_source as plans;
use erpx_platform_runtime_server::public::http_support::HeaderMap;
use erpx_platform_runtime_server::public::postgres::DatabasePool;
use serde_json::{Value, json};
use sqlx::{AssertSqlSafe, Row};

const DDL: &str = "\
CREATE TABLE planning_scenarios(id text primary key,company_id text,branch_id text,warehouse_id text,specification_id text,specification_version bigint,demand_quantity_milli bigint,due_date text,capacity_minutes bigint,shortages_json text,context_json text,status text,created_by text,version bigint,created_at bigint,updated_at bigint);\
CREATE TABLE planning_resource_allocations(id text primary key,scenario_id text,resource_id text,work_date text,minutes bigint,created_by text,created_at bigint,released_at bigint);\
CREATE TABLE production_resources(id text primary key,company_id text,branch_id text,code text,name text,daily_minutes bigint,work_weekdays_json text,status text,version bigint,created_by text,created_at bigint,updated_at bigint);\
INSERT INTO planning_scenarios VALUES \
 ('scenario','company','branch','warehouse','spec',2,2000,'2026-10-04',120,'[]','{}','calculated','planner',3,100,300),\
 ('scenario-f','foreign','branch-f','warehouse','spec',2,1000,'2026-10-06',30,'[]','{}','calculated','planner',1,100,100);\
INSERT INTO production_resources VALUES ('resource','company','branch','RES','Resource',480,'[1,2,3,4,5]','active',5,'planner',100,300);\
INSERT INTO planning_resource_allocations VALUES \
 ('a1','scenario','resource','2026-11-24',30,'planner',100,NULL),\
 ('a2','scenario','resource','2026-11-24',15,'planner',100,NULL),\
 ('a3','scenario','resource','2026-11-24',60,'planner',100,200);";

fn admin_absent() -> bool {
    if std::env::var("ERPX_TEST_ADMIN_URL").is_err() {
        eprintln!("skipping Planning plan-execute Postgres: ERPX_TEST_ADMIN_URL absent");
        true
    } else {
        false
    }
}

fn sql(kind: &str) -> &'static str {
    plans::plan(kind).expect("registered kind").sql
}

async fn execute(
    reader: &PgLaneRead,
    kind: &'static str,
    values: &[Value],
) -> Result<Value, erpx_platform_shared_server::public::BusinessError> {
    let headers = HeaderMap::new();
    handle_plan(
        reader,
        LanePlanRequest {
            host: "acme.example.com",
            holding_slug: "acme",
            headers: &headers,
            kind,
            sql: sql(kind),
            values,
        },
    )
    .await
}

async fn scenario_version(pool: &DatabasePool, id: &str) -> (i64, i64) {
    let row = sqlx::query("SELECT version,updated_at FROM planning_scenarios WHERE id=$1")
        .bind(id)
        .fetch_one(pool.raw())
        .await
        .unwrap();
    (row.get("version"), row.get("updated_at"))
}

#[tokio::test]
async fn executed_plans_run_full_payload_against_postgres() {
    if admin_absent() {
        return;
    }
    fixture::with_database(4, |pool| async move {
        sqlx::raw_sql(AssertSqlSafe(DDL.to_owned()))
            .execute(pool.raw())
            .await
            .unwrap();
        let reader = PgLaneRead::new(pool.clone());

        let allocated = execute(
            &reader,
            plans::RD_CAPACITY_ALLOCATED_MINUTES,
            &[json!("resource"), json!("2026-11-24")],
        )
        .await
        .unwrap();
        assert_eq!(allocated["rows"][0]["minutes"], json!(45));

        let descriptor = execute(
            &reader,
            plans::RD_ATTACHMENT_SCENARIO_DESCRIPTOR,
            &[json!("scenario"), json!("company")],
        )
        .await
        .unwrap();
        assert_eq!(descriptor["rows"].as_array().unwrap().len(), 1);
        assert_eq!(descriptor["rows"][0]["company_id"], json!("company"));
        assert_eq!(descriptor["rows"][0]["version"], json!(3));

        let foreign_company = execute(
            &reader,
            plans::RD_ATTACHMENT_SCENARIO_DESCRIPTOR,
            &[json!("scenario"), json!("foreign")],
        )
        .await
        .unwrap();
        assert_eq!(foreign_company["rows"].as_array().unwrap().len(), 0);

        let foreign_row = execute(
            &reader,
            plans::RD_ATTACHMENT_SCENARIO_DESCRIPTOR,
            &[json!("scenario-f"), json!("company")],
        )
        .await
        .unwrap();
        assert_eq!(foreign_row["rows"].as_array().unwrap().len(), 0);

        let guard_true = execute(
            &reader,
            plans::RD_GUARD_ATTACHMENT_SCENARIO_VERSION,
            &[json!("scenario"), json!("company"), json!(3)],
        )
        .await
        .unwrap();
        assert_eq!(guard_true["value"], json!(true));

        let guard_stale = execute(
            &reader,
            plans::RD_GUARD_ATTACHMENT_SCENARIO_VERSION,
            &[json!("scenario"), json!("company"), json!(2)],
        )
        .await
        .unwrap();
        assert_eq!(guard_stale["value"], json!(false));

        let guard_foreign = execute(
            &reader,
            plans::RD_GUARD_ATTACHMENT_SCENARIO_VERSION,
            &[json!("scenario"), json!("foreign"), json!(3)],
        )
        .await
        .unwrap();
        assert_eq!(guard_foreign["value"], json!(false));

        let step_foreign = execute(
            &reader,
            plans::WR_ATTACHMENT_SCENARIO_VERSION_STEP,
            &[json!(400), json!("scenario"), json!("foreign"), json!(3)],
        )
        .await
        .unwrap();
        assert_eq!(step_foreign["affected"], json!(0));
        assert_eq!(scenario_version(&pool, "scenario").await, (3, 300));

        let step_foreign_row = execute(
            &reader,
            plans::WR_ATTACHMENT_SCENARIO_VERSION_STEP,
            &[json!(400), json!("scenario-f"), json!("company"), json!(1)],
        )
        .await
        .unwrap();
        assert_eq!(step_foreign_row["affected"], json!(0));
        assert_eq!(scenario_version(&pool, "scenario-f").await, (1, 100));

        let step = execute(
            &reader,
            plans::WR_ATTACHMENT_SCENARIO_VERSION_STEP,
            &[json!(400), json!("scenario"), json!("company"), json!(3)],
        )
        .await
        .unwrap();
        assert_eq!(step["affected"], json!(1));
        assert_eq!(scenario_version(&pool, "scenario").await, (4, 400));

        let step_replay = execute(
            &reader,
            plans::WR_ATTACHMENT_SCENARIO_VERSION_STEP,
            &[json!(400), json!("scenario"), json!("company"), json!(3)],
        )
        .await
        .unwrap();
        assert_eq!(step_replay["affected"], json!(0));
        assert_eq!(scenario_version(&pool, "scenario").await, (4, 400));

        let composite = execute(
            &reader,
            plans::RD_CAPACITY_ALLOCATED_MINUTES,
            &[json!({"x": 1}), json!("2026-11-24")],
        )
        .await
        .unwrap_err();
        assert_eq!(composite.code, "PLANNING_LANE36_PLAN_INVALID");
    })
    .await;
}
