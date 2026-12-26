use erpx_platform_runtime_server::public::postgres::{
    DatabaseConfig, DatabasePool, MigrationTrack, PgTransactionError, PoolLimits, connect_pool,
    load_migrations, migrate_database,
};
use erpx_platform_shared_server::public::{BusinessError, CompanyId, TimestampMillis};
use erpx_procurement_server::public::native_r3_rfq::{
    PgRfqWrite, RfqActor, RfqDemand, RfqInsertPlan, RfqProductFact, RfqWriteRepository,
    rfq_read_in_unit,
};
use serde_json::Value;
use sqlx::{AssertSqlSafe, Connection, PgConnection, Row, postgres::PgConnectOptions};
use std::{
    str::FromStr,
    sync::atomic::{AtomicU64, Ordering},
    time::Duration,
};

const NOW_MS: i64 = 100;
const FAR_MS: i64 = 1_800_000_060_000;

fn now() -> TimestampMillis {
    TimestampMillis::new(NOW_MS)
}

fn denied<T: std::fmt::Debug>(result: Result<T, PgTransactionError<BusinessError>>, code: &str) {
    match result.unwrap_err() {
        PgTransactionError::Business(error) => assert_eq!(error.code, code),
        other => panic!("expected a business failure, got {other:?}"),
    }
}

fn actor(
    company: &str,
    user: &str,
    branch: Option<&str>,
    permissions: &[&str],
    expires_at: i64,
) -> RfqActor {
    RfqActor {
        user_id: user.to_owned(),
        assignment_id: "assignment-a".into(),
        company_id: CompanyId::new(company).unwrap(),
        branch_id: branch.map(str::to_owned),
        department_id: None,
        revision: 1,
        assignment_version: 1,
        permissions: permissions.iter().map(|value| (*value).to_owned()).collect(),
        expires_at,
    }
}

fn buyer() -> RfqActor {
    actor(
        "company",
        "maker",
        Some("branch"),
        &["commerce.read", "commerce.purchase"],
        FAR_MS,
    )
}

fn reader() -> RfqActor {
    actor("company", "maker", Some("branch"), &["commerce.read"], FAR_MS)
}

fn unscoped() -> RfqActor {
    actor("company", "maker", None, &["commerce.read"], FAR_MS)
}

fn other_branch() -> RfqActor {
    actor(
        "company",
        "maker",
        Some("branch-b"),
        &["commerce.read", "commerce.purchase"],
        FAR_MS,
    )
}

fn foreign_actor() -> RfqActor {
    actor(
        "foreign",
        "maker",
        Some("foreign"),
        &["commerce.read", "commerce.purchase"],
        FAR_MS,
    )
}

fn denied_actor() -> RfqActor {
    actor("company", "maker", Some("branch"), &[], FAR_MS)
}

fn expired() -> RfqActor {
    actor(
        "company",
        "maker",
        Some("branch"),
        &["commerce.read", "commerce.purchase"],
        NOW_MS,
    )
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

async fn setup(pool: &DatabasePool) {
    migrate(pool).await;
    sqlx::raw_sql(
        "INSERT INTO organization_nodes(id,kind,slug,display_name,parent_id,company_id,branch_id,status,hierarchy_revision)VALUES\
         ('company','company','company','Company',NULL,'company','company','active',1),\
         ('branch','branch','branch','Branch','company','company','branch','active',1),\
         ('branch-b','branch','branch-b','Branch B','company','company','branch-b','active',1),\
         ('foreign','company','foreign','Foreign Company',NULL,'foreign','foreign','active',1);\
         INSERT INTO finance_charts(id,company_id,name,base_currency,created_by,created_at,updated_at)VALUES\
         ('chart-1','company','Main chart','THB','fixture',0,0);\
         INSERT INTO finance_accounts(id,chart_id,company_id,code,name,category,currency,status,created_at,updated_at)VALUES\
         ('clearing','chart-1','company','1100','Goods receipt clearing','asset','THB','active',0,0),\
         ('inventory-acc','chart-1','company','1200','Inventory','asset','THB','active',0,0),\
         ('payable','chart-1','company','2100','Accounts payable','liability','THB','active',0,0),\
         ('tax-acc','chart-1','company','2200','Input tax','asset','THB','active',0,0),\
         ('receivable','chart-1','company','1101','Accounts receivable','asset','THB','active',0,0),\
         ('revenue','chart-1','company','4000','Revenue','revenue','THB','active',0,0),\
         ('cogs','chart-1','company','5000','COGS','expense','THB','active',0,0),\
         ('output-tax','chart-1','company','2201','Output tax','liability','THB','active',0,0),\
         ('cash','chart-1','company','1000','Cash','asset','THB','active',0,0);\
         INSERT INTO commerce_settings(company_id,chart_id,currency,receivable_account_id,payable_account_id,revenue_account_id,inventory_account_id,clearing_account_id,cogs_account_id,input_tax_account_id,output_tax_account_id,cash_account_id)VALUES\
         ('company','chart-1','THB','receivable','payable','revenue','inventory-acc','clearing','cogs','tax-acc','output-tax','cash');\
         INSERT INTO commerce_warehouses(id,company_id,branch_id,code,name,status,version)VALUES\
         ('warehouse','company','branch','W1','Warehouse','active',1),\
         ('warehouse-foreign','foreign','foreign','W2','Foreign Warehouse','active',1);\
         INSERT INTO commerce_products(id,company_id,sku,name,unit,price_minor,tax_bps,status,version)VALUES\
         ('product','company','P1','Live product','each',100,700,'active',1);\
         INSERT INTO finance_parties(id,company_id,kind,code,name,currency,tax_registration,payment_terms_days,credit_limit_minor,status,version,created_at,updated_at)VALUES\
         ('supplier-1','company','supplier','SUP-1','Supplier One','THB',NULL,30,0,'active',1,0,0);\
         INSERT INTO procurement_rfqs(id,company_id,branch_id,department_id,warehouse_id,currency,title,demand_evidence,needed_date,status,created_by,version,created_at,updated_at)VALUES\
         ('rfq-1','company','branch',NULL,'warehouse','THB','Live chairs quote','Demand from facilities team','2027-02-01','collecting','maker',1,100,300),\
         ('rfq-2','company','branch-b',NULL,'warehouse','THB','Second branch quote','Demand from second branch','2027-02-02','collecting','maker',1,100,200),\
         ('foreign-rfq','foreign','foreign',NULL,'warehouse-foreign','THB','Foreign quote','Foreign demand','2027-02-01','collecting','maker',1,100,300);\
         INSERT INTO procurement_rfq_lines(id,rfq_id,product_id,description,unit,quantity_milli,ordinal)VALUES\
         ('line-1','rfq-1','product','Live product','each',12500,0),\
         ('line-2','rfq-2','product','Live product','each',5000,0);\
         INSERT INTO procurement_rfq_events(id,rfq_id,version,action,actor_id,evidence,selected_offer_id,created_at)VALUES\
         ('event-1','rfq-1',1,'created','maker','Demand from facilities team',NULL,100)",
    )
    .execute(pool.raw())
    .await
    .unwrap();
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
        let name = format!("erpx_dev_rust_supexit_{token}");
        let lease = format!("erpx-rust-supply-exit-test:{token}");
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

fn ids(data: &Value) -> Vec<&str> {
    data["rfqs"]
        .as_array()
        .unwrap()
        .iter()
        .map(|row| row["id"].as_str().unwrap())
        .collect()
}

async fn counts(pool: &DatabasePool) -> (i64, i64, i64) {
    sqlx::query_as(
        "SELECT \
         (SELECT count(*) FROM procurement_rfqs),\
         (SELECT count(*) FROM procurement_rfq_lines),\
         (SELECT count(*) FROM procurement_rfq_events)",
    )
    .fetch_one(pool.raw())
    .await
    .unwrap()
}

async fn workspace(
    connection: &mut PgConnection,
    actor: &RfqActor,
) -> Result<Value, PgTransactionError<BusinessError>> {
    rfq_read_in_unit(connection, actor, now(), None).await
}

async fn detail(
    connection: &mut PgConnection,
    actor: &RfqActor,
    id: &str,
) -> Result<Value, PgTransactionError<BusinessError>> {
    rfq_read_in_unit(connection, actor, now(), Some(id)).await
}

#[test]
fn workspace_read_allowed_denied_missing_and_reread() {
    with_database(|pool| {
        Box::pin(async move {
            setup(&pool).await;
            let mut connection = pool.raw().acquire().await.unwrap();
            let before = counts(&pool).await;
            assert_eq!(before, (3, 2, 1));
            let all = workspace(&mut connection, &buyer()).await.unwrap();
            assert_eq!(ids(&all), vec!["rfq-1"]);
            assert_eq!(all["currency"], "THB");
            assert_eq!(all["canPrepare"], true);
            let products = all["products"].as_array().unwrap();
            assert_eq!(products.len(), 1);
            assert_eq!(products[0]["sku"], "P1");
            assert_eq!(products[0]["name"], "Live product");
            let warehouses = all["warehouses"].as_array().unwrap();
            assert_eq!(warehouses.len(), 1);
            assert_eq!(warehouses[0]["id"], "warehouse");
            let suppliers = all["suppliers"].as_array().unwrap();
            assert_eq!(suppliers.len(), 1);
            assert_eq!(suppliers[0]["id"], "supplier-1");
            assert_eq!(suppliers[0]["name"], "Supplier One");
            let main = all["rfqs"].as_array().unwrap()[0].clone();
            assert_eq!(main["title"], "Live chairs quote");
            assert_eq!(main["status"], "collecting");
            assert_eq!(main["version"], 1);
            assert_eq!(main["updated_at"], 300);
            assert!(main["request_version"].is_null());
            assert!(main["request_evidence_version"].is_null());
            let unscoped_rows = workspace(&mut connection, &unscoped()).await.unwrap();
            assert_eq!(ids(&unscoped_rows), vec!["rfq-1", "rfq-2"]);
            assert_eq!(unscoped_rows["canPrepare"], false);
            let scoped_out = workspace(&mut connection, &other_branch())
                .await
                .unwrap();
            assert_eq!(ids(&scoped_out), vec!["rfq-2"]);
            let reread = workspace(&mut connection, &buyer()).await.unwrap();
            assert_eq!(
                serde_json::to_string(&reread).unwrap(),
                serde_json::to_string(&all).unwrap()
            );
            let foreign_rows = workspace(&mut connection, &foreign_actor())
                .await
                .unwrap();
            assert_eq!(ids(&foreign_rows), vec!["foreign-rfq"]);
            let ghost = actor("ghost", "maker", None, &["commerce.read"], FAR_MS);
            let ghost_rows = workspace(&mut connection, &ghost).await.unwrap();
            assert!(ids(&ghost_rows).is_empty());
            assert_eq!(ghost_rows["currency"], "");
            denied(
                workspace(&mut connection, &denied_actor()).await,
                "PERMISSION_REQUIRED",
            );
            denied(
                workspace(&mut connection, &expired()).await,
                "WORK_CONTEXT_EXPIRED",
            );
            assert_eq!(counts(&pool).await, before);
            sqlx::query(
                "UPDATE procurement_rfqs SET title='Live chairs quote renamed',updated_at=400 WHERE id='rfq-1'",
            )
            .execute(pool.raw())
            .await
            .unwrap();
            let after = workspace(&mut connection, &buyer()).await.unwrap();
            assert_eq!(ids(&after), vec!["rfq-1"]);
            assert_eq!(after["rfqs"][0]["title"], "Live chairs quote renamed");
            assert_eq!(after["rfqs"][0]["updated_at"], 400);
        })
    });
}

#[test]
fn detail_read_allowed_denied_missing_and_reread() {
    with_database(|pool| {
        Box::pin(async move {
            setup(&pool).await;
            let mut connection = pool.raw().acquire().await.unwrap();
            let before = counts(&pool).await;
            assert_eq!(before, (3, 2, 1));
            let first = detail(&mut connection, &buyer(), "rfq-1").await.unwrap();
            let rfq = &first["rfq"];
            assert_eq!(rfq["id"], "rfq-1");
            assert_eq!(rfq["company_id"], "company");
            assert_eq!(rfq["branch_id"], "branch");
            assert_eq!(rfq["warehouse_id"], "warehouse");
            assert_eq!(rfq["title"], "Live chairs quote");
            assert_eq!(rfq["status"], "collecting");
            assert_eq!(rfq["currency"], "THB");
            assert_eq!(rfq["version"], 1);
            assert_eq!(rfq["created_by"], "maker");
            assert_eq!(rfq["needed_date"], "2027-02-01");
            assert!(rfq["department_id"].is_null());
            assert!(rfq["request_id"].is_null());
            assert!(rfq["request_version"].is_null());
            assert!(rfq["request_evidence_version"].is_null());
            assert!(rfq["request_items_json"].is_null());
            assert!(rfq["selected_offer_id"].is_null());
            let lines = first["lines"].as_array().unwrap();
            assert_eq!(lines.len(), 1);
            assert_eq!(lines[0]["id"], "line-1");
            assert_eq!(lines[0]["product_id"], "product");
            assert_eq!(lines[0]["description"], "Live product");
            assert_eq!(lines[0]["unit"], "each");
            assert_eq!(lines[0]["quantity_milli"], 12500);
            assert_eq!(lines[0]["ordinal"], 0);
            assert!(lines[0]["request_item_ordinal"].is_null());
            assert!(lines[0]["request_quantity_milli"].is_null());
            assert!(lines[0]["request_unit"].is_null());
            assert!(lines[0]["request_units_per_product_unit_milli"].is_null());
            assert!(first["offers"].as_array().unwrap().is_empty());
            assert!(first["offerLines"].as_array().unwrap().is_empty());
            assert!(first["current"].as_array().unwrap().is_empty());
            let events = first["events"].as_array().unwrap();
            assert_eq!(events.len(), 1);
            assert_eq!(events[0]["action"], "created");
            assert_eq!(events[0]["version"], 1);
            assert_eq!(first["sourceBlocked"], false);
            assert!(first["sourceState"].is_null());
            assert_eq!(first["canPrepare"], true);
            assert_eq!(first["canApprove"], false);
            assert!(first["currentRequestVersion"].is_null());
            let second = detail(&mut connection, &buyer(), "rfq-1").await.unwrap();
            assert_eq!(
                serde_json::to_string(&second).unwrap(),
                serde_json::to_string(&first).unwrap()
            );
            let reader_detail = detail(&mut connection, &reader(), "rfq-1").await.unwrap();
            assert_eq!(reader_detail["canPrepare"], false);
            assert_eq!(reader_detail["rfq"]["id"], "rfq-1");
            let foreign_detail = detail(&mut connection, &foreign_actor(), "foreign-rfq")
                .await
                .unwrap();
            assert_eq!(foreign_detail["rfq"]["company_id"], "foreign");
            assert_eq!(foreign_detail["rfq"]["title"], "Foreign quote");
            denied(
                detail(&mut connection, &buyer(), "rfq-missing").await,
                "RFQ_NOT_FOUND",
            );
            denied(
                detail(&mut connection, &foreign_actor(), "rfq-1").await,
                "RFQ_NOT_FOUND",
            );
            denied(
                detail(&mut connection, &buyer(), "rfq-2").await,
                "RFQ_NOT_FOUND",
            );
            denied(
                detail(&mut connection, &denied_actor(), "rfq-1").await,
                "PERMISSION_REQUIRED",
            );
            denied(
                detail(&mut connection, &expired(), "rfq-1").await,
                "WORK_CONTEXT_EXPIRED",
            );
            denied(
                detail(&mut connection, &buyer(), "").await,
                "PROCUREMENT_RFQ_WORKSPACE_UNAVAILABLE",
            );
            assert_eq!(counts(&pool).await, before);
            sqlx::query(
                "UPDATE procurement_rfqs SET title='Live chairs quote renamed' WHERE id='rfq-1'",
            )
            .execute(pool.raw())
            .await
            .unwrap();
            let after = detail(&mut connection, &buyer(), "rfq-1").await.unwrap();
            assert_eq!(after["rfq"]["title"], "Live chairs quote renamed");
            assert_eq!(after["rfq"]["version"], 1);
            assert_eq!(after["lines"].as_array().unwrap().len(), 1);
        })
    });
}

#[test]
fn typed_null_write_then_read_back() {
    with_database(|pool| {
        Box::pin(async move {
            setup(&pool).await;
            let before = counts(&pool).await;
            assert_eq!(before, (3, 2, 1));
            {
                let mut connection = pool.raw().acquire().await.unwrap();
                let mut tx = connection
                    .begin_with("BEGIN ISOLATION LEVEL SERIALIZABLE")
                    .await
                    .unwrap();
                let plan = RfqInsertPlan {
                    id: "rfq-null-write".into(),
                    department_id: None,
                    warehouse_id: "warehouse".into(),
                    currency: "THB".into(),
                    title: "Typed null quote".into(),
                    demand_evidence: "No source request".into(),
                    needed_date: "2027-03-01".into(),
                    source_request_id: None,
                    source_request_version: None,
                    source_evidence_version: None,
                    source_items_json: None,
                };
                let demand = RfqDemand {
                    ordinal: 0,
                    product: RfqProductFact {
                        id: "product".into(),
                        name: "Live product".into(),
                        unit: "each".into(),
                        version: 1,
                    },
                    quantity_milli: 2000,
                    mapping: None,
                };
                {
                    let mut repository = PgRfqWrite::new(&mut tx);
                    repository
                        .insert_rfq(&buyer(), "branch", &plan, TimestampMillis::new(99))
                        .await
                        .unwrap();
                    repository.insert_line("rfq-null-write", &demand).await.unwrap();
                }
                let nulls: (bool, bool) = sqlx::query_as(
                    "SELECT request_version IS NULL, request_evidence_version IS NULL \
                     FROM procurement_rfqs WHERE id='rfq-null-write'",
                )
                .fetch_one(&mut *tx)
                .await
                .unwrap();
                assert_eq!(nulls, (true, true));
                let line_nulls: (bool, bool, bool, bool) = sqlx::query_as(
                    "SELECT request_item_ordinal IS NULL, request_quantity_milli IS NULL, \
                     request_unit IS NULL, request_units_per_product_unit_milli IS NULL \
                     FROM procurement_rfq_lines WHERE rfq_id='rfq-null-write'",
                )
                .fetch_one(&mut *tx)
                .await
                .unwrap();
                assert_eq!(line_nulls, (true, true, true, true));
                tx.commit().await.unwrap();
            }
            let mut connection = pool.raw().acquire().await.unwrap();
            let read = detail(&mut connection, &buyer(), "rfq-null-write")
                .await
                .unwrap();
            assert_eq!(read["rfq"]["id"], "rfq-null-write");
            assert_eq!(read["rfq"]["title"], "Typed null quote");
            assert_eq!(read["rfq"]["status"], "collecting");
            assert_eq!(read["rfq"]["version"], 1);
            assert!(read["rfq"]["request_id"].is_null());
            assert!(read["rfq"]["request_version"].is_null());
            assert!(read["rfq"]["request_evidence_version"].is_null());
            assert!(read["rfq"]["request_items_json"].is_null());
            let lines = read["lines"].as_array().unwrap();
            assert_eq!(lines.len(), 1);
            assert_eq!(lines[0]["quantity_milli"], 2000);
            assert!(lines[0]["request_item_ordinal"].is_null());
            assert!(lines[0]["request_quantity_milli"].is_null());
            assert!(lines[0]["request_unit"].is_null());
            assert!(lines[0]["request_units_per_product_unit_milli"].is_null());
            let listed = workspace(&mut connection, &buyer()).await.unwrap();
            assert_eq!(ids(&listed), vec!["rfq-1", "rfq-null-write"]);
            let written = listed["rfqs"]
                .as_array()
                .unwrap()
                .iter()
                .find(|row| row["id"] == "rfq-null-write")
                .unwrap()
                .clone();
            assert!(written["request_version"].is_null());
            assert!(written["request_evidence_version"].is_null());
            denied(
                detail(&mut connection, &denied_actor(), "rfq-null-write").await,
                "PERMISSION_REQUIRED",
            );
            assert_eq!(
                counts(&pool).await,
                (before.0 + 1, before.1 + 1, before.2)
            );
        })
    });
}
