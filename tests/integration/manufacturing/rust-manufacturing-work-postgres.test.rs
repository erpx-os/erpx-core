//! Native Manufacturing work-queue rows on migrated PostgreSQL.
//!
//! Proves the owner `open-orders` plan executes on the caller's
//! serializable transaction with Company/branch scope, terminal
//! orders stay out, authorization denial empties the queue, and the
//! read mutates nothing. Registration note for the lead: this file
//! needs a `[[test]]` entry (`manufacturing_work_postgres`) in
//! `modules/manufacturing/server/Cargo.toml`; the manifest is
//! outside this slice's claimed scope.
#![allow(dead_code)]
#[path = "../../support/rust-postgres.rs"]
mod fixture;

use erpx_manufacturing_server::public::bom::BomActor;
use erpx_manufacturing_server::public::manufacturing_work::{
    ManufacturingWorkRow, PgManufacturingWork, manufacturing_work,
};
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, MigrationTrack, PgTransactionError, PgUnitOfWork, TransactionOptions,
    load_migrations, migrate_database,
};
use erpx_platform_shared_server::public::{
    BusinessError, CompanyId, FailureKind, RecordId, TimestampMillis,
};
use sqlx::{AssertSqlSafe, Connection};

const NOW: TimestampMillis = TimestampMillis::new(1_800_000_000_000);

fn actor(company_id: &str, branch: Option<&str>) -> BomActor {
    BomActor {
        user_id: "operator".into(),
        company_id: CompanyId::new(company_id).unwrap(),
        branch_id: branch.map(|value| RecordId::new(value).unwrap()),
        department_id: None,
        permissions: vec!["records.read".into()],
        modules: vec!["manufacturing".into()],
        expires_at: NOW.get() + 60_000,
    }
}

/// (order id, company, branch, warehouse, spec, status, planned milli, updated_at)
const ORDERS: &[(&str, &str, &str, &str, &str, &str, i64, i64)] = &[
    (
        "order-planned",
        "company",
        "branch",
        "warehouse",
        "spec",
        "planned",
        1_500,
        300,
    ),
    (
        "order-running",
        "company",
        "branch",
        "warehouse",
        "spec",
        "in_progress",
        10_000,
        200,
    ),
    (
        "order-qc",
        "company",
        "branch",
        "warehouse",
        "spec",
        "awaiting_qc",
        2_500,
        100,
    ),
    (
        "order-qcfail",
        "company",
        "branch",
        "warehouse",
        "spec",
        "qc_failed",
        3_000,
        50,
    ),
    (
        "order-done",
        "company",
        "branch",
        "warehouse",
        "spec",
        "completed",
        5_000,
        400,
    ),
    (
        "order-cancelled",
        "company",
        "branch",
        "warehouse",
        "spec",
        "cancelled",
        5_000,
        500,
    ),
    (
        "order-other-branch",
        "company",
        "branch-2",
        "warehouse-2",
        "spec",
        "reserved",
        750,
        600,
    ),
    (
        "order-foreign",
        "foreign",
        "foreign-branch",
        "foreign-warehouse",
        "spec-foreign",
        "planned",
        1_000,
        700,
    ),
];

async fn setup(pool: &DatabasePool) {
    let root =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../migrations/postgres");
    let files = load_migrations(root, MigrationTrack::HoldingWrite)
        .await
        .unwrap();
    migrate_database(pool, MigrationTrack::HoldingWrite, &files)
        .await
        .unwrap();
    let mut sql = String::from(
        "INSERT INTO organization_nodes(id,kind,slug,display_name,parent_id,company_id,branch_id,status,hierarchy_revision) VALUES \
         ('company','company','company','Company',NULL,'company',NULL,'active',1),\
         ('branch','branch','branch','Branch',NULL,'company',NULL,'active',1),\
         ('branch-2','branch','branch-2','Branch 2',NULL,'company',NULL,'active',1),\
         ('foreign','company','foreign','Foreign',NULL,'foreign',NULL,'active',1),\
         ('foreign-branch','branch','foreign-branch','Foreign branch',NULL,'foreign',NULL,'active',1);\
         INSERT INTO commerce_products(id,company_id,sku,name,unit,price_minor,tax_bps,status,version) VALUES \
         ('output','company','OUT','Bounded output','each',1000,0,'active',1),\
         ('foreign-output','foreign','FOUT','Foreign output','each',1000,0,'active',1);\
         INSERT INTO commerce_warehouses(id,company_id,branch_id,code,name,status,version) VALUES \
         ('warehouse','company','branch','WH1','Main warehouse','active',1),\
         ('warehouse-2','company','branch-2','WH2','Second warehouse','active',1),\
         ('foreign-warehouse','foreign','foreign-branch','FWH1','Foreign warehouse','active',1);\
         INSERT INTO manufacturing_specifications(id,company_id,name,mode,output_product_id,batch_quantity_milli,expected_yield_bps,status,created_by,reviewed_by,version,created_at,updated_at) VALUES \
         ('spec','company','Bounded assembly','bom','output',10000,9800,'approved','maker','reviewer',2,100,100),\
         ('spec-foreign','foreign','Foreign assembly','bom','foreign-output',10000,9800,'approved','maker','reviewer',2,100,100);",
    );
    for (index, (id, company, branch, warehouse, spec, status, planned, updated)) in
        ORDERS.iter().enumerate()
    {
        sql.push_str(&format!(
            "INSERT INTO planning_scenarios(id,company_id,branch_id,warehouse_id,specification_id,specification_version,demand_quantity_milli,due_date,capacity_minutes,shortages_json,status,created_by,version,created_at,updated_at) \
             VALUES ('scenario-{index}','{company}','{branch}','{warehouse}','{spec}',2,{planned},'2026-12-31',480,'[]','released','maker',1,100,{updated});\
             INSERT INTO planning_recommendations(id,scenario_id,scenario_version,recommended_quantity_milli,required_minutes,feasible_date,status,created_by,reviewed_by,version,created_at,updated_at) \
             VALUES ('recommendation-{index}','scenario-{index}',1,{planned},60,'2026-12-31','approved','maker','reviewer',2,100,{updated});\
             INSERT INTO manufacturing_orders(id,company_id,branch_id,warehouse_id,recommendation_id,specification_id,specification_version,planned_quantity_milli,status,created_by,version,created_at,updated_at) \
             VALUES ('{id}','{company}','{branch}','{warehouse}','recommendation-{index}','{spec}',2,{planned},'{status}','maker',1,100,{updated});",
        ));
    }
    // Every interpolated value is a fixed literal from the ORDERS table above.
    sqlx::raw_sql(AssertSqlSafe(sql))
        .execute(pool.raw())
        .await
        .unwrap();
}

async fn read(
    pool: &DatabasePool,
    actor: BomActor,
) -> Result<Vec<ManufacturingWorkRow>, PgTransactionError<BusinessError>> {
    PgUnitOfWork::new(pool.clone())
        .run(TransactionOptions::default(), move |connection| {
            let actor = actor.clone();
            Box::pin(async move {
                let mut repository = PgManufacturingWork::new(connection);
                manufacturing_work(&mut repository, &actor, NOW)
                    .await
                    .map_err(PgTransactionError::from)
            })
        })
        .await
}

fn ids(rows: &[ManufacturingWorkRow]) -> Vec<&str> {
    rows.iter().map(|row| row.id.as_str()).collect()
}

async fn order_snapshot(pool: &DatabasePool) -> String {
    sqlx::query_scalar(
        "SELECT string_agg(id || ':' || status || ':' || version::text || ':' || updated_at::text, ',' ORDER BY id) FROM manufacturing_orders",
    )
    .fetch_one(pool.raw())
    .await
    .unwrap()
}

#[tokio::test]
async fn scoped_open_orders_present_in_plan_order() {
    fixture::with_database(2, |pool| async move {
        setup(&pool).await;
        let rows = read(&pool, actor("company", Some("branch"))).await.unwrap();
        assert_eq!(
            ids(&rows),
            vec!["order-planned", "order-running", "order-qc", "order-qcfail"]
        );

        let planned = &rows[0];
        assert_eq!(planned.specification_name, "Bounded assembly");
        assert_eq!(planned.planned_quantity_milli, 1_500);
        let shown = planned.presentation();
        assert_eq!(shown.title, "Production · Bounded assembly");
        assert_eq!(shown.detail, "1.5 planned");
        assert_eq!(shown.status, "planned");
        assert_eq!(shown.next_action, "Reserve materials");
        assert_eq!(shown.due_at, None);
        assert_eq!(shown.blocker, None);
        assert_eq!(shown.href, "/manufacturing/order-planned");
        assert_eq!(rows[1].next_action(), "Report output");
        assert_eq!(rows[1].presentation().detail, "10 planned");
        assert_eq!(rows[2].next_action(), "Record QC disposition");
        assert_eq!(rows[2].presentation().detail, "2.5 planned");
        assert_eq!(rows[3].next_action(), "Report output");
        assert_eq!(rows[3].presentation().detail, "3 planned");

        // Department never scopes orders: a department-scoped actor
        // (branch None) sees the same Company rows as the unscoped
        // actor, and branch+department equals branch-only.
        let mut dept_only = actor("company", None);
        dept_only.department_id = Some(RecordId::new("dept-1").unwrap());
        assert_eq!(
            ids(&read(&pool, dept_only).await.unwrap()),
            vec![
                "order-other-branch",
                "order-planned",
                "order-running",
                "order-qc",
                "order-qcfail"
            ]
        );
        let mut branch_dept = actor("company", Some("branch"));
        branch_dept.department_id = Some(RecordId::new("dept-1").unwrap());
        assert_eq!(
            ids(&read(&pool, branch_dept).await.unwrap()),
            vec!["order-planned", "order-running", "order-qc", "order-qcfail"]
        );

        // A read must not create or delete owner source rows.
        let orders: i64 = sqlx::query_scalar("SELECT count(*) FROM manufacturing_orders")
            .fetch_one(pool.raw())
            .await
            .unwrap();
        assert_eq!(orders, ORDERS.len() as i64);
    })
    .await;
}

#[tokio::test]
async fn unscoped_and_foreign_company_scope_is_exact() {
    fixture::with_database(2, |pool| async move {
        setup(&pool).await;
        let unscoped = read(&pool, actor("company", None)).await.unwrap();
        assert_eq!(
            ids(&unscoped),
            vec![
                "order-other-branch",
                "order-planned",
                "order-running",
                "order-qc",
                "order-qcfail"
            ]
        );
        assert_eq!(unscoped[0].next_action(), "Issue materials");
        assert_eq!(unscoped[0].presentation().detail, "0.75 planned");

        let foreign = read(&pool, actor("foreign", Some("foreign-branch")))
            .await
            .unwrap();
        assert_eq!(ids(&foreign), vec!["order-foreign"]);
        assert_eq!(foreign[0].specification_name, "Foreign assembly");
    })
    .await;
}

#[tokio::test]
async fn denial_is_empty_and_stale_context_propagates() {
    fixture::with_database(2, |pool| async move {
        setup(&pool).await;
        let before = order_snapshot(&pool).await;
        let mut denied = actor("company", Some("branch"));
        denied.permissions.clear();
        assert!(read(&pool, denied).await.unwrap().is_empty());

        let mut no_module = actor("company", Some("branch"));
        no_module.modules = vec!["planning".into()];
        assert!(read(&pool, no_module).await.unwrap().is_empty());

        let mut expired = actor("company", Some("branch"));
        expired.expires_at = NOW.get();
        match read(&pool, expired).await {
            Err(PgTransactionError::Business(error)) => {
                assert_eq!(error.kind, FailureKind::Conflict);
                assert_eq!(error.code, "WORK_CONTEXT_CHANGED");
            }
            other => panic!("expected the stale-context failure, got {other:?}"),
        }
        assert_eq!(order_snapshot(&pool).await, before);

        let first = read(&pool, actor("company", Some("branch"))).await.unwrap();
        let replay = read(&pool, actor("company", Some("branch"))).await.unwrap();
        assert_eq!(replay, first);
        assert_eq!(
            ids(&first),
            vec!["order-planned", "order-running", "order-qc", "order-qcfail"]
        );
        assert_eq!(order_snapshot(&pool).await, before);
    })
    .await;
}

#[tokio::test]
async fn read_requires_a_serializable_caller_transaction() {
    fixture::with_database(1, |pool| async move {
        setup(&pool).await;
        let who = actor("company", Some("branch"));
        let mut connection = pool.raw().acquire().await.unwrap();
        let error = PgManufacturingWork::new(&mut connection)
            .read_rows(&who)
            .await
            .unwrap_err();
        match error {
            PgTransactionError::Persistence(error) => {
                assert_eq!(error.code, "MANUFACTURING_WORK_TRANSACTION_REQUIRED")
            }
            other => panic!("expected a transaction guard, got {other:?}"),
        }
        drop(connection);

        let mut connection = pool.raw().acquire().await.unwrap();
        let mut transaction = connection
            .begin_with("BEGIN ISOLATION LEVEL READ COMMITTED")
            .await
            .unwrap();
        let error = PgManufacturingWork::new(&mut transaction)
            .read_rows(&who)
            .await
            .unwrap_err();
        match error {
            PgTransactionError::Persistence(error) => {
                assert_eq!(error.code, "MANUFACTURING_WORK_SERIALIZABLE_REQUIRED")
            }
            other => panic!("expected a serializable guard, got {other:?}"),
        }
        transaction.rollback().await.unwrap();
    })
    .await;
}
