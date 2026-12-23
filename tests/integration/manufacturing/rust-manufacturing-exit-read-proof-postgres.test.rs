use erpx_manufacturing_server::public::bom::{
    BomActor, BomRegister, BomSpecification, PgBomRead, bom_register, bom_specification,
};
use erpx_manufacturing_server::public::manufacturing_work::{
    ManufacturingWorkRow, PgManufacturingWork, manufacturing_work,
};
use erpx_planning_server::public::planning::{
    PgPlanningWorkspaceRead, PlanningActor, PlanningWorkspace, planning_workspace,
};
use erpx_platform_runtime_server::public::postgres::{
    DatabaseConfig, DatabasePool, MigrationTrack, PgTransactionError, PgUnitOfWork, PoolLimits,
    TransactionOptions, connect_pool, load_migrations, migrate_database,
};
use erpx_platform_shared_server::public::{
    BusinessError, CompanyId, FailureKind, RecordId, TimestampMillis,
};
use sqlx::{AssertSqlSafe, Connection, PgConnection, Row, postgres::PgConnectOptions};
use std::{
    str::FromStr,
    sync::atomic::{AtomicU64, Ordering},
    time::Duration,
};

const NOW: TimestampMillis = TimestampMillis::new(1_800_000_000_000);

fn denied_kind(
    result: Result<Vec<ManufacturingWorkRow>, PgTransactionError<BusinessError>>,
    code: &str,
    kind: FailureKind,
) {
    match result.unwrap_err() {
        PgTransactionError::Business(error) => {
            assert_eq!(error.code, code);
            assert_eq!(error.kind, kind);
        }
        other => panic!("expected a business failure, got {other:?}"),
    }
}

fn denied_specification_not_found(
    result: Result<BomSpecification, PgTransactionError<BusinessError>>,
) {
    match result.unwrap_err() {
        PgTransactionError::Business(error) => {
            assert_eq!(error.code, "SPECIFICATION_NOT_FOUND");
            assert_eq!(error.kind, FailureKind::NotFound);
        }
        other => panic!("expected a business failure, got {other:?}"),
    }
}

fn denied_persistence<T: std::fmt::Debug>(
    result: Result<T, PgTransactionError<BusinessError>>,
    code: &str,
) {
    match result.unwrap_err() {
        PgTransactionError::Persistence(error) => assert_eq!(error.code, code),
        other => panic!("expected a persistence failure, got {other:?}"),
    }
}

fn bom_actor(company: &str, branch: Option<&str>) -> BomActor {
    BomActor {
        user_id: "operator".into(),
        company_id: CompanyId::new(company).unwrap(),
        branch_id: branch.map(|value| RecordId::new(value).unwrap()),
        department_id: None,
        permissions: vec!["records.read".into()],
        modules: vec!["manufacturing".into()],
        expires_at: NOW.get() + 60_000,
    }
}

fn planning_actor(company: &str, branch: Option<&str>) -> PlanningActor {
    PlanningActor {
        user_id: "planner".into(),
        company_id: CompanyId::new(company).unwrap(),
        branch_id: branch.map(|value| RecordId::new(value).unwrap()),
        department_id: None,
        permissions: vec!["records.read".into()],
        modules: vec!["planning".into()],
        expires_at: NOW.get() + 60_000,
    }
}

async fn migrate(pool: &DatabasePool) {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../migrations/postgres");
    let files = load_migrations(root, MigrationTrack::HoldingWrite)
        .await
        .unwrap();
    migrate_database(pool, MigrationTrack::HoldingWrite, &files)
        .await
        .unwrap();
}

async fn seed_base(pool: &DatabasePool) {
    sqlx::raw_sql(
        "INSERT INTO organization_nodes(id,kind,slug,display_name,parent_id,company_id,branch_id,status,hierarchy_revision)VALUES\
         ('company','company','company','Company',NULL,'company',NULL,'active',1),\
         ('branch','branch','branch','Branch',NULL,'company',NULL,'active',1),\
         ('branch-2','branch','branch-2','Branch 2',NULL,'company',NULL,'active',1),\
         ('foreign','company','foreign','Foreign',NULL,'foreign',NULL,'active',1),\
         ('foreign-branch','branch','foreign-branch','Foreign branch',NULL,'foreign',NULL,'active',1);\
         INSERT INTO commerce_products(id,company_id,sku,name,unit,price_minor,tax_bps,status,version)VALUES\
         ('output','company','OUT','Bounded output','each',1000,0,'active',1),\
         ('material-a','company','MA','Material A','each',100,0,'active',1),\
         ('material-b','company','MB','Material B','each',250,0,'active',1),\
         ('foreign-output','foreign','FOUT','Foreign output','each',1000,0,'active',1),\
         ('foreign-material','foreign','FMA','Foreign material','each',100,0,'active',1);\
         INSERT INTO commerce_warehouses(id,company_id,branch_id,code,name,status,version)VALUES\
         ('warehouse','company','branch','WH','Warehouse','active',1),\
         ('warehouse-2','company','branch-2','WH2','Warehouse 2','active',1),\
         ('foreign-warehouse','foreign','foreign-branch','WHF','Foreign warehouse','active',1);\
         INSERT INTO production_resources(id,company_id,branch_id,code,name,daily_minutes,work_weekdays_json,status,version,created_by,created_at,updated_at)VALUES\
         ('resource','company','branch','CELL','Assembly cell',480,'[1,2,3,4,5]','active',1,'planner',10,20),\
         ('resource-b','company','branch-2','CELLB','Assembly cell B',240,'[1,2,3,4,5]','active',1,'planner',10,20),\
         ('foreign-resource','foreign','foreign-branch','CELLF','Foreign cell',480,'[1,2,3,4,5]','active',1,'planner',10,20);\
         INSERT INTO manufacturing_specifications(id,company_id,name,mode,output_product_id,batch_quantity_milli,expected_yield_bps,status,created_by,reviewed_by,version,created_at,updated_at)VALUES\
         ('spec-draft','company','Draft assembly','bom','output',10000,9800,'draft','maker',NULL,1,100,100),\
         ('spec-approved','company','Approved formula','formula','output',5000,9900,'draft','maker',NULL,1,100,300),\
         ('spec-foreign','foreign','Foreign BOM','bom','foreign-output',10000,9800,'draft','maker',NULL,1,100,100);\
         INSERT INTO manufacturing_specification_lines(id,specification_id,product_id,quantity_milli,substitution_group,ordinal)VALUES\
         ('line-a','spec-draft','material-a',1500,NULL,0),\
         ('line-b','spec-draft','material-b',2500,'secondary',1),\
         ('line-approved','spec-approved','material-a',5000,NULL,0),\
         ('line-foreign','spec-foreign','foreign-material',1000,NULL,0);\
         INSERT INTO manufacturing_specification_operations(id,specification_id,resource_id,name,setup_minutes,run_minutes_per_batch,ordinal)VALUES\
         ('operation-draft','spec-draft','resource','Assemble',5,30,0),\
         ('operation-approved','spec-approved','resource','Blend',10,45,0),\
         ('operation-foreign','spec-foreign','foreign-resource','Foreign assemble',5,30,0);\
         UPDATE manufacturing_specifications SET status='approved',reviewed_by='reviewer',version=2 WHERE id='spec-approved';",
    )
    .execute(pool.raw())
    .await
    .unwrap();
}

async fn seed_planning(pool: &DatabasePool) {
    sqlx::raw_sql(
        "INSERT INTO production_resource_calendar(resource_id,work_date,available_minutes,reason,version,updated_by,updated_at)VALUES\
         ('resource','2026-10-04',120,'Verified shutdown',1,'planner',20),\
         ('resource-b','2026-10-04',60,'Branch B shutdown',1,'planner',20),\
         ('foreign-resource','2026-10-04',90,'Foreign shutdown',1,'planner',20);\
         INSERT INTO planning_scenarios(id,company_id,branch_id,warehouse_id,specification_id,specification_version,demand_quantity_milli,due_date,capacity_minutes,shortages_json,status,created_by,version,created_at,updated_at,context_json)VALUES\
         ('scenario','company','branch','warehouse','spec-approved',2,2000,'2026-10-04',120,\
          '[{\"productId\":\"material-a\",\"requiredMilli\":4000,\"availableMilli\":1000,\"incomingMilli\":2000,\"shortageMilli\":1000}]',\
          'calculated','planner',1,100,300,\
          '{\"capacityBasis\":\"approved_routing_resource_calendar\",\"comparison\":{\"scenarioId\":\"scenario-b\",\"sourceVersion\":1,\"shortageDeltaMilli\":-500,\"requiredMinutesDelta\":30,\"feasibleDate\":\"2026-10-05\",\"currentFeasibleDate\":\"2026-10-04\"}}'),\
         ('scenario-b','company','branch-2','warehouse-2','spec-approved',2,3000,'2026-10-05',60,'[]','calculated','planner',1,100,200,'{}'),\
         ('scenario-f','foreign','foreign-branch','foreign-warehouse','spec-foreign',2,1000,'2026-10-06',30,'[]','calculated','planner',1,100,100,'{}');\
         INSERT INTO planning_recommendations(id,scenario_id,scenario_version,recommended_quantity_milli,required_minutes,feasible_date,status,created_by,reviewed_by,version,created_at,updated_at)VALUES\
         ('recommendation','scenario',1,2000,60,'2026-10-04','proposed','planner',NULL,1,100,300),\
         ('recommendation-b','scenario-b',1,3000,30,'2026-10-05','approved','planner','reviewer',2,100,200),\
         ('recommendation-f','scenario-f',1,1000,15,'2026-10-06','proposed','planner',NULL,1,100,100);\
         INSERT INTO planning_resource_allocations(id,scenario_id,resource_id,work_date,minutes,created_by,created_at,released_at)VALUES\
         ('allocation','scenario','resource','2026-10-04',60,'planner',150,NULL),\
         ('allocation-released','scenario','resource','2026-10-05',30,'planner',150,200),\
         ('allocation-b','scenario-b','resource-b','2026-10-04',20,'planner',150,NULL),\
         ('allocation-f','scenario-f','foreign-resource','2026-10-04',10,'planner',150,NULL);",
    )
    .execute(pool.raw())
    .await
    .unwrap();
}

async fn seed_work(pool: &DatabasePool) {
    let sql = "INSERT INTO planning_scenarios(id,company_id,branch_id,warehouse_id,specification_id,specification_version,demand_quantity_milli,due_date,capacity_minutes,shortages_json,status,created_by,version,created_at,updated_at)VALUES\
     ('scenario-w0','company','branch','warehouse','spec-approved',2,1500,'2026-12-31',480,'[]','released','maker',1,100,300),\
     ('scenario-w1','company','branch','warehouse','spec-approved',2,10000,'2026-12-31',480,'[]','released','maker',1,100,200),\
     ('scenario-w2','company','branch','warehouse','spec-approved',2,2500,'2026-12-31',480,'[]','released','maker',1,100,100),\
     ('scenario-w3','company','branch','warehouse','spec-approved',2,3000,'2026-12-31',480,'[]','released','maker',1,100,50),\
     ('scenario-w4','company','branch','warehouse','spec-approved',2,5000,'2026-12-31',480,'[]','released','maker',1,100,400),\
     ('scenario-w5','company','branch','warehouse','spec-approved',2,5000,'2026-12-31',480,'[]','released','maker',1,100,500),\
     ('scenario-w6','company','branch-2','warehouse-2','spec-approved',2,750,'2026-12-31',480,'[]','released','maker',1,100,600),\
     ('scenario-w7','foreign','foreign-branch','foreign-warehouse','spec-foreign',2,1000,'2026-12-31',480,'[]','released','maker',1,100,700);\
     INSERT INTO planning_recommendations(id,scenario_id,scenario_version,recommended_quantity_milli,required_minutes,feasible_date,status,created_by,reviewed_by,version,created_at,updated_at)VALUES\
     ('recommendation-w0','scenario-w0',1,1500,60,'2026-12-31','approved','maker','reviewer',2,100,300),\
     ('recommendation-w1','scenario-w1',1,10000,60,'2026-12-31','approved','maker','reviewer',2,100,200),\
     ('recommendation-w2','scenario-w2',1,2500,60,'2026-12-31','approved','maker','reviewer',2,100,100),\
     ('recommendation-w3','scenario-w3',1,3000,60,'2026-12-31','approved','maker','reviewer',2,100,50),\
     ('recommendation-w4','scenario-w4',1,5000,60,'2026-12-31','approved','maker','reviewer',2,100,400),\
     ('recommendation-w5','scenario-w5',1,5000,60,'2026-12-31','approved','maker','reviewer',2,100,500),\
     ('recommendation-w6','scenario-w6',1,750,60,'2026-12-31','approved','maker','reviewer',2,100,600),\
     ('recommendation-w7','scenario-w7',1,1000,60,'2026-12-31','approved','maker','reviewer',2,100,700);\
     INSERT INTO manufacturing_orders(id,company_id,branch_id,warehouse_id,recommendation_id,specification_id,specification_version,planned_quantity_milli,status,created_by,version,created_at,updated_at)VALUES\
     ('order-planned','company','branch','warehouse','recommendation-w0','spec-approved',2,1500,'planned','maker',1,100,300),\
     ('order-running','company','branch','warehouse','recommendation-w1','spec-approved',2,10000,'in_progress','maker',1,100,200),\
     ('order-qc','company','branch','warehouse','recommendation-w2','spec-approved',2,2500,'awaiting_qc','maker',1,100,100),\
     ('order-qcfail','company','branch','warehouse','recommendation-w3','spec-approved',2,3000,'qc_failed','maker',1,100,50),\
     ('order-done','company','branch','warehouse','recommendation-w4','spec-approved',2,5000,'completed','maker',1,100,400),\
     ('order-cancelled','company','branch','warehouse','recommendation-w5','spec-approved',2,5000,'cancelled','maker',1,100,500),\
     ('order-other-branch','company','branch-2','warehouse-2','recommendation-w6','spec-approved',2,750,'reserved','maker',1,100,600),\
     ('order-foreign','foreign','foreign-branch','foreign-warehouse','recommendation-w7','spec-foreign',2,1000,'planned','maker',1,100,700);";
    sqlx::raw_sql(sql).execute(pool.raw()).await.unwrap();
}

fn with_database<F, Fut>(test: F)
where
    F: FnOnce(DatabasePool) -> Fut,
    Fut: std::future::Future<Output = ()>,
{
    sqlx::test_block_on(async move {
        let admin_url = std::env::var("ERPX_TEST_ADMIN_URL")
            .expect("ERPX_TEST_ADMIN_URL required for isolated native Postgres tests");
        let admin_options = PgConnectOptions::from_str(&admin_url).expect("invalid test admin URL");
        assert_eq!(admin_options.get_host(), "127.0.0.1");
        assert!(
            matches!(admin_options.get_port(), 5432 | 49152),
            "only the shared or ERPX macOS development PostgreSQL port is authorized"
        );
        assert_eq!(admin_options.get_database(), Some("postgres"));
        assert_eq!(admin_options.get_username(), "erpx_test_admin");
        let mut admin = PgConnection::connect_with(&admin_options)
            .await
            .expect("test administrator unavailable");
        static NEXT_DATABASE: AtomicU64 = AtomicU64::new(0);
        let token = format!(
            "{}{}{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos(),
            NEXT_DATABASE.fetch_add(1, Ordering::SeqCst)
        );
        let name = format!("erpx_dev_rust_mfgexit_{token}");
        let lease = format!("erpx-rust-manufacturing-exit-test:{token}");
        sqlx::raw_sql(AssertSqlSafe(format!(
            "CREATE DATABASE \"{name}\" TEMPLATE template0"
        )))
        .execute(&mut admin)
        .await
        .unwrap();
        sqlx::raw_sql(AssertSqlSafe(format!(
            "REVOKE CONNECT ON DATABASE \"{name}\" FROM PUBLIC; COMMENT ON DATABASE \"{name}\" IS '{lease}'"
        )))
        .execute(&mut admin)
        .await
        .unwrap();
        let config = DatabaseConfig::from_options(admin_options.clone().database(&name)).unwrap();
        let pool = connect_pool(
            &config,
            PoolLimits {
                max_connections: 2,
                acquire_timeout: Duration::from_secs(5),
            },
        )
        .await
        .unwrap();
        test(pool.clone()).await;
        pool.close().await;
        let ownership = sqlx::query(
            "SELECT pg_get_userbyid(datdba)::text owner,shobj_description(oid,'pg_database') lease FROM pg_database WHERE datname=$1",
        )
        .bind(&name)
        .fetch_one(&mut admin)
        .await
        .unwrap();
        assert_eq!(ownership.get::<String, _>("owner"), "erpx_test_admin");
        assert_eq!(ownership.get::<String, _>("lease"), lease);
        for attempt in 0..30 {
            match sqlx::raw_sql(AssertSqlSafe(format!("DROP DATABASE \"{name}\"")))
                .execute(&mut admin)
                .await
            {
                Ok(_) => break,
                Err(error)
                    if error.as_database_error().and_then(|e| e.code()).as_deref()
                        == Some("55006")
                        && attempt < 29 =>
                {
                    std::thread::sleep(Duration::from_millis(100))
                }
                Err(error) => panic!(
                    "owned test database cleanup failed (SQLSTATE {:?})",
                    error.as_database_error().and_then(|e| e.code())
                ),
            }
        }
    });
}

async fn read_bom(
    pool: &DatabasePool,
    actor: BomActor,
) -> Result<BomRegister, PgTransactionError<BusinessError>> {
    PgUnitOfWork::new(pool.clone())
        .run(TransactionOptions::default(), move |connection| {
            let actor = actor.clone();
            Box::pin(async move {
                let mut repository = PgBomRead::new(connection);
                bom_register(&actor, &mut repository, NOW).await
            })
        })
        .await
}

async fn read_bom_specification(
    pool: &DatabasePool,
    actor: BomActor,
    id: &str,
) -> Result<BomSpecification, PgTransactionError<BusinessError>> {
    let id = id.to_owned();
    PgUnitOfWork::new(pool.clone())
        .run(TransactionOptions::default(), move |connection| {
            let actor = actor.clone();
            let id = id.clone();
            Box::pin(async move {
                let mut repository = PgBomRead::new(connection);
                bom_specification(&actor, &mut repository, &id, NOW).await
            })
        })
        .await
}

async fn read_planning(
    pool: &DatabasePool,
    actor: PlanningActor,
) -> Result<PlanningWorkspace, PgTransactionError<BusinessError>> {
    PgUnitOfWork::new(pool.clone())
        .run(TransactionOptions::default(), move |connection| {
            let actor = actor.clone();
            Box::pin(async move {
                let mut repository = PgPlanningWorkspaceRead::new(connection);
                planning_workspace(&actor, &mut repository, NOW).await
            })
        })
        .await
}

async fn read_work(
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

fn spec_ids(register: &BomRegister) -> Vec<&str> {
    register
        .specifications
        .iter()
        .map(|row| row.id.as_str())
        .collect()
}

#[test]
fn bom_read_allowed_denied_missing_and_reread() {
    with_database(|pool| {
        Box::pin(async move {
            migrate(&pool).await;
            seed_base(&pool).await;
            let all = read_bom(&pool, bom_actor("company", Some("branch")))
                .await
                .unwrap();
            assert_eq!(spec_ids(&all), vec!["spec-approved", "spec-draft"]);
            let draft = all
                .specifications
                .iter()
                .find(|row| row.id == "spec-draft")
                .unwrap();
            assert_eq!(draft.company_id, "company");
            assert_eq!(draft.name, "Draft assembly");
            assert_eq!(draft.mode, "bom");
            assert_eq!(draft.output_product_id, "output");
            assert_eq!(draft.batch_quantity_milli, 10_000);
            assert_eq!(draft.expected_yield_bps, 9_800);
            assert_eq!(draft.status, "draft");
            assert_eq!(draft.created_by, "maker");
            assert_eq!(draft.reviewed_by, None);
            assert_eq!(draft.version, 1);
            assert_eq!(
                draft
                    .lines
                    .iter()
                    .map(|line| (line.id.as_str(), line.product_id.as_str(), line.quantity_milli, line.ordinal))
                    .collect::<Vec<_>>(),
                vec![
                    ("line-a", "material-a", 1_500, 0),
                    ("line-b", "material-b", 2_500, 1)
                ]
            );
            assert_eq!(draft.lines[1].substitution_group.as_deref(), Some("secondary"));
            assert_eq!(draft.operations.len(), 1);
            assert_eq!(draft.operations[0].id, "operation-draft");
            assert_eq!(draft.operations[0].resource_name, "Assembly cell");
            assert_eq!(draft.operations[0].name, "Assemble");
            assert_eq!(draft.operations[0].setup_minutes, 5);
            assert_eq!(draft.operations[0].run_minutes_per_batch, 30);
            let approved = all
                .specifications
                .iter()
                .find(|row| row.id == "spec-approved")
                .unwrap();
            assert_eq!(approved.mode, "formula");
            assert_eq!(approved.status, "approved");
            assert_eq!(approved.reviewed_by.as_deref(), Some("reviewer"));
            assert_eq!(approved.version, 2);
            assert_eq!(approved.lines[0].quantity_milli, 5_000);
            let reread = read_bom(&pool, bom_actor("company", Some("branch")))
                .await
                .unwrap();
            assert_eq!(reread, all);
            let foreign_rows = read_bom(&pool, bom_actor("foreign", Some("foreign-branch")))
                .await
                .unwrap();
            assert_eq!(spec_ids(&foreign_rows), vec!["spec-foreign"]);
            assert_eq!(foreign_rows.specifications[0].company_id, "foreign");
            assert_eq!(foreign_rows.specifications[0].lines[0].product_id, "foreign-material");
            let ghost = read_bom(&pool, bom_actor("ghost", None)).await.unwrap();
            assert!(ghost.specifications.is_empty());
            let mut no_permission = bom_actor("company", Some("branch"));
            no_permission.permissions.clear();
            match read_bom(&pool, no_permission).await {
                Err(PgTransactionError::Business(error)) => {
                    assert_eq!(error.code, "MANUFACTURING_BOM_PERMISSION_REQUIRED");
                    assert_eq!(error.kind, FailureKind::Forbidden);
                }
                other => panic!("expected the permission failure, got {other:?}"),
            }
            let mut wrong_module = bom_actor("company", Some("branch"));
            wrong_module.modules = vec!["planning".into()];
            match read_bom(&pool, wrong_module).await {
                Err(PgTransactionError::Business(error)) => {
                    assert_eq!(error.code, "MANUFACTURING_BOM_MODULE_FORBIDDEN");
                    assert_eq!(error.kind, FailureKind::Forbidden);
                }
                other => panic!("expected the module failure, got {other:?}"),
            }
            let mut expired = bom_actor("company", Some("branch"));
            expired.expires_at = NOW.get();
            match read_bom(&pool, expired).await {
                Err(PgTransactionError::Business(error)) => {
                    assert_eq!(error.code, "WORK_CONTEXT_CHANGED");
                    assert_eq!(error.kind, FailureKind::Conflict);
                }
                other => panic!("expected the expiry failure, got {other:?}"),
            }
            let mut connection = pool.raw().acquire().await.unwrap();
            denied_persistence(
                PgBomRead::new(&mut connection)
                    .register(&CompanyId::new("company").unwrap())
                    .await,
                "MANUFACTURING_BOM_TRANSACTION_REQUIRED",
            );
            drop(connection);
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut transaction = connection
                .begin_with("BEGIN ISOLATION LEVEL READ COMMITTED")
                .await
                .unwrap();
            denied_persistence(
                PgBomRead::new(&mut transaction)
                    .register(&CompanyId::new("company").unwrap())
                    .await,
                "MANUFACTURING_BOM_SERIALIZABLE_REQUIRED",
            );
            transaction.rollback().await.unwrap();
            drop(connection);
            let found = read_bom_specification(
                &pool,
                bom_actor("company", Some("branch")),
                "spec-draft",
            )
            .await
            .unwrap();
            assert_eq!(found, draft.clone());
            denied_specification_not_found(
                read_bom_specification(
                    &pool,
                    bom_actor("company", Some("branch")),
                    "spec-foreign",
                )
                .await,
            );
            denied_specification_not_found(
                read_bom_specification(
                    &pool,
                    bom_actor("foreign", Some("foreign-branch")),
                    "spec-draft",
                )
                .await,
            );
            denied_specification_not_found(
                read_bom_specification(
                    &pool,
                    bom_actor("company", Some("branch")),
                    "spec-missing",
                )
                .await,
            );
            let mut by_id_no_permission = bom_actor("company", Some("branch"));
            by_id_no_permission.permissions.clear();
            match read_bom_specification(&pool, by_id_no_permission, "spec-draft").await {
                Err(PgTransactionError::Business(error)) => {
                    assert_eq!(error.code, "MANUFACTURING_BOM_PERMISSION_REQUIRED");
                    assert_eq!(error.kind, FailureKind::Forbidden);
                }
                other => panic!("expected the permission failure, got {other:?}"),
            }
            let unchanged = read_bom(&pool, bom_actor("company", Some("branch")))
                .await
                .unwrap();
            assert_eq!(unchanged, all);
            let foreign_found = read_bom_specification(
                &pool,
                bom_actor("foreign", Some("foreign-branch")),
                "spec-foreign",
            )
            .await
            .unwrap();
            assert_eq!(foreign_found, foreign_rows.specifications[0].clone());
            sqlx::query(
                "UPDATE manufacturing_specifications SET name='Draft assembly renamed',updated_at=400 WHERE id='spec-draft'",
            )
            .execute(pool.raw())
            .await
            .unwrap();
            let after = read_bom(&pool, bom_actor("company", Some("branch")))
                .await
                .unwrap();
            assert_eq!(spec_ids(&after), vec!["spec-draft", "spec-approved"]);
            assert_eq!(after.specifications[0].name, "Draft assembly renamed");
            assert_eq!(after.specifications[0].updated_at, 400);
            assert_eq!(after.specifications[1].id, "spec-approved");
        })
    });
}

fn scenario_ids(workspace: &PlanningWorkspace) -> Vec<&str> {
    workspace.scenarios.iter().map(|row| row.id.as_str()).collect()
}

#[test]
fn planning_read_allowed_denied_missing_and_reread() {
    with_database(|pool| {
        Box::pin(async move {
            migrate(&pool).await;
            seed_base(&pool).await;
            seed_planning(&pool).await;
            let branch = read_planning(&pool, planning_actor("company", Some("branch")))
                .await
                .unwrap();
            assert_eq!(scenario_ids(&branch), vec!["scenario"]);
            let scenario = &branch.scenarios[0];
            assert_eq!(scenario.company_id, "company");
            assert_eq!(scenario.branch_id, "branch");
            assert_eq!(scenario.warehouse_id, "warehouse");
            assert_eq!(scenario.specification_id, "spec-approved");
            assert_eq!(scenario.specification_version, 2);
            assert_eq!(scenario.demand_quantity_milli, 2_000);
            assert_eq!(scenario.due_date, "2026-10-04");
            assert_eq!(scenario.capacity_minutes, 120);
            assert_eq!(scenario.status, "calculated");
            assert_eq!(scenario.shortages.len(), 1);
            assert_eq!(scenario.shortages[0].product_id, "material-a");
            assert_eq!(scenario.shortages[0].required_milli, 4_000);
            assert_eq!(scenario.shortages[0].available_milli, 1_000);
            assert_eq!(scenario.shortages[0].incoming_milli, 2_000);
            assert_eq!(scenario.shortages[0].shortage_milli, 1_000);
            assert_eq!(
                scenario.context.capacity_basis.as_deref(),
                Some("approved_routing_resource_calendar")
            );
            assert_eq!(branch.recommendations.len(), 1);
            assert_eq!(branch.recommendations[0].id, "recommendation");
            assert_eq!(branch.recommendations[0].status, "proposed");
            assert_eq!(branch.recommendations[0].scenario_id, "scenario");
            assert_eq!(branch.recommendations[0].reviewed_by, None);
            assert_eq!(
                branch.resources.iter().map(|row| row.id.as_str()).collect::<Vec<_>>(),
                vec!["resource"]
            );
            assert_eq!(branch.resources[0].name, "Assembly cell");
            assert_eq!(branch.resources[0].work_weekdays, vec![1, 2, 3, 4, 5]);
            assert_eq!(branch.calendar.len(), 1);
            assert_eq!(branch.calendar[0].resource_id, "resource");
            assert_eq!(branch.calendar[0].available_minutes, 120);
            assert_eq!(
                branch.allocations.iter().map(|row| row.id.as_str()).collect::<Vec<_>>(),
                vec!["allocation"]
            );
            let unscoped = read_planning(&pool, planning_actor("company", None))
                .await
                .unwrap();
            assert_eq!(scenario_ids(&unscoped), vec!["scenario", "scenario-b"]);
            assert_eq!(
                unscoped
                    .recommendations
                    .iter()
                    .map(|row| row.id.as_str())
                    .collect::<Vec<_>>(),
                vec!["recommendation", "recommendation-b"]
            );
            assert_eq!(
                unscoped.resources.iter().map(|row| row.id.as_str()).collect::<Vec<_>>(),
                vec!["resource", "resource-b"]
            );
            assert_eq!(unscoped.calendar.len(), 2);
            assert_eq!(
                unscoped.allocations.iter().map(|row| row.id.as_str()).collect::<Vec<_>>(),
                vec!["allocation", "allocation-b"]
            );
            let reread = read_planning(&pool, planning_actor("company", Some("branch")))
                .await
                .unwrap();
            assert_eq!(reread, branch);
            let foreign_rows =
                read_planning(&pool, planning_actor("foreign", Some("foreign-branch")))
                    .await
                    .unwrap();
            assert_eq!(scenario_ids(&foreign_rows), vec!["scenario-f"]);
            assert_eq!(foreign_rows.recommendations[0].id, "recommendation-f");
            assert_eq!(foreign_rows.resources[0].id, "foreign-resource");
            let ghost = read_planning(&pool, planning_actor("ghost", None))
                .await
                .unwrap();
            assert!(ghost.scenarios.is_empty());
            assert!(ghost.recommendations.is_empty());
            assert!(ghost.resources.is_empty());
            assert!(ghost.calendar.is_empty());
            assert!(ghost.allocations.is_empty());
            let mut no_permission = planning_actor("company", Some("branch"));
            no_permission.permissions.clear();
            match read_planning(&pool, no_permission).await {
                Err(PgTransactionError::Business(error)) => {
                    assert_eq!(error.code, "PLANNING_PERMISSION_REQUIRED");
                    assert_eq!(error.kind, FailureKind::Forbidden);
                }
                other => panic!("expected the permission failure, got {other:?}"),
            }
            let mut wrong_module = planning_actor("company", Some("branch"));
            wrong_module.modules = vec!["manufacturing".into()];
            match read_planning(&pool, wrong_module).await {
                Err(PgTransactionError::Business(error)) => {
                    assert_eq!(error.code, "PLANNING_MODULE_FORBIDDEN");
                    assert_eq!(error.kind, FailureKind::Forbidden);
                }
                other => panic!("expected the module failure, got {other:?}"),
            }
            let mut expired = planning_actor("company", Some("branch"));
            expired.expires_at = NOW.get();
            match read_planning(&pool, expired).await {
                Err(PgTransactionError::Business(error)) => {
                    assert_eq!(error.code, "WORK_CONTEXT_CHANGED");
                    assert_eq!(error.kind, FailureKind::Conflict);
                }
                other => panic!("expected the expiry failure, got {other:?}"),
            }
            let mut connection = pool.raw().acquire().await.unwrap();
            denied_persistence(
                PgPlanningWorkspaceRead::new(&mut connection)
                    .workspace(&planning_actor("company", Some("branch")))
                    .await,
                "PLANNING_WORKSPACE_TRANSACTION_REQUIRED",
            );
            drop(connection);
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut transaction = connection
                .begin_with("BEGIN ISOLATION LEVEL READ COMMITTED")
                .await
                .unwrap();
            denied_persistence(
                PgPlanningWorkspaceRead::new(&mut transaction)
                    .workspace(&planning_actor("company", Some("branch")))
                    .await,
                "PLANNING_WORKSPACE_SERIALIZABLE_REQUIRED",
            );
            transaction.rollback().await.unwrap();
            drop(connection);
            sqlx::query(
                "UPDATE planning_scenarios SET capacity_minutes=240,updated_at=400 WHERE id='scenario'",
            )
            .execute(pool.raw())
            .await
            .unwrap();
            let after = read_planning(&pool, planning_actor("company", Some("branch")))
                .await
                .unwrap();
            assert_eq!(scenario_ids(&after), vec!["scenario"]);
            assert_eq!(after.scenarios[0].capacity_minutes, 240);
            assert_eq!(after.scenarios[0].updated_at, 400);
            assert_eq!(after.scenarios[0].shortages.len(), 1);
        })
    });
}

fn work_ids(rows: &[ManufacturingWorkRow]) -> Vec<&str> {
    rows.iter().map(|row| row.id.as_str()).collect()
}

#[test]
fn work_read_allowed_denied_missing_and_reread() {
    with_database(|pool| {
        Box::pin(async move {
            migrate(&pool).await;
            seed_base(&pool).await;
            seed_work(&pool).await;
            let rows = read_work(&pool, bom_actor("company", Some("branch")))
                .await
                .unwrap();
            assert_eq!(
                work_ids(&rows),
                vec!["order-planned", "order-running", "order-qc", "order-qcfail"]
            );
            assert_eq!(rows[0].specification_name, "Approved formula");
            assert_eq!(rows[0].planned_quantity_milli, 1_500);
            assert_eq!(rows[0].status, "planned");
            assert_eq!(rows[0].updated_at, 300);
            assert_eq!(rows[1].status, "in_progress");
            assert_eq!(rows[2].status, "awaiting_qc");
            assert_eq!(rows[3].status, "qc_failed");
            let unscoped = read_work(&pool, bom_actor("company", None)).await.unwrap();
            assert_eq!(
                work_ids(&unscoped),
                vec![
                    "order-other-branch",
                    "order-planned",
                    "order-running",
                    "order-qc",
                    "order-qcfail"
                ]
            );
            let reread = read_work(&pool, bom_actor("company", Some("branch")))
                .await
                .unwrap();
            assert_eq!(reread, rows);
            let foreign_rows =
                read_work(&pool, bom_actor("foreign", Some("foreign-branch")))
                    .await
                    .unwrap();
            assert_eq!(work_ids(&foreign_rows), vec!["order-foreign"]);
            assert_eq!(foreign_rows[0].specification_name, "Foreign BOM");
            let ghost = read_work(&pool, bom_actor("ghost", None)).await.unwrap();
            assert!(ghost.is_empty());
            let mut no_permission = bom_actor("company", Some("branch"));
            no_permission.permissions.clear();
            assert!(read_work(&pool, no_permission).await.unwrap().is_empty());
            let mut wrong_module = bom_actor("company", Some("branch"));
            wrong_module.modules = vec!["planning".into()];
            assert!(read_work(&pool, wrong_module).await.unwrap().is_empty());
            let mut expired = bom_actor("company", Some("branch"));
            expired.expires_at = NOW.get();
            denied_kind(
                read_work(&pool, expired).await,
                "WORK_CONTEXT_CHANGED",
                FailureKind::Conflict,
            );
            let mut connection = pool.raw().acquire().await.unwrap();
            denied_persistence(
                PgManufacturingWork::new(&mut connection)
                    .read_rows(&bom_actor("company", Some("branch")))
                    .await,
                "MANUFACTURING_WORK_TRANSACTION_REQUIRED",
            );
            drop(connection);
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut transaction = connection
                .begin_with("BEGIN ISOLATION LEVEL READ COMMITTED")
                .await
                .unwrap();
            denied_persistence(
                PgManufacturingWork::new(&mut transaction)
                    .read_rows(&bom_actor("company", Some("branch")))
                    .await,
                "MANUFACTURING_WORK_SERIALIZABLE_REQUIRED",
            );
            transaction.rollback().await.unwrap();
            drop(connection);
            let quantity = sqlx::query(
                "UPDATE manufacturing_orders SET planned_quantity_milli=9999 WHERE id='order-planned'",
            )
            .execute(pool.raw())
            .await
            .unwrap_err();
            assert_eq!(
                quantity
                    .as_database_error()
                    .and_then(|error| error.code())
                    .as_deref(),
                Some("23514")
            );
            sqlx::query(
                "UPDATE manufacturing_orders SET status='completed' WHERE id='order-planned'",
            )
            .execute(pool.raw())
            .await
            .unwrap();
            let after = read_work(&pool, bom_actor("company", Some("branch")))
                .await
                .unwrap();
            assert_eq!(work_ids(&after), vec!["order-running", "order-qc", "order-qcfail"]);
            assert_eq!(after[0].planned_quantity_milli, 10_000);
        })
    });
}
