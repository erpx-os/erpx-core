use erpx_inventory_server::public::availability_read::{
    AvailabilityRow, lock_availability_sources, read_availability,
};
use erpx_inventory_server::public::movement_read::{
    MovementRow, encode_cursor, lock_movement_sources, read_movements,
};
use erpx_inventory_server::public::native_reorder_reads::{
    ReorderReadActor, read_reorder_policies_pg,
};
use erpx_inventory_server::public::stock_register::{
    StockRegister, lock_stock_register_sources, read_stock_register,
};
use erpx_platform_runtime_server::public::postgres::{
    DatabaseConfig, DatabasePool, MigrationTrack, PgTransactionError, PgUnitOfWork, PoolLimits,
    TransactionOptions, connect_pool, load_migrations, migrate_database,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::Value;
use sqlx::{AssertSqlSafe, Connection, PgConnection, Row, postgres::PgConnectOptions};
use std::{
    str::FromStr,
    sync::atomic::{AtomicU64, Ordering},
    time::Duration,
};

fn denied<T: std::fmt::Debug>(
    result: Result<T, PgTransactionError<BusinessError>>,
    kind: FailureKind,
    code: &str,
) {
    let error = match result.unwrap_err() {
        PgTransactionError::Business(error) => error,
        other => panic!("expected an owner business failure, got {other:?}"),
    };
    assert_eq!(error.kind, kind);
    assert_eq!(error.code, code);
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
        "INSERT INTO organization_nodes(id,kind,slug,display_name,company_id)VALUES('company','company','company','Company','company'),('foreign','company','foreign','Foreign','foreign');\
         INSERT INTO organization_nodes(id,kind,slug,display_name,parent_id,company_id,branch_id)VALUES\
           ('branch','branch','branch','Branch','company','company','branch'),\
           ('branch-two','branch','branch-two','Second branch','company','company','branch-two'),\
           ('foreign-branch','branch','foreign-branch','Foreign branch','foreign','foreign','foreign-branch');\
         INSERT INTO finance_charts(id,company_id,name,base_currency,created_by,created_at,updated_at)VALUES('chart','company','Primary','THB','maker',0,0),('chart-foreign','foreign','Foreign','THB','maker',0,0),('chart-empty','empty-co','Empty','THB','maker',0,0);\
         INSERT INTO commerce_warehouses(id,company_id,branch_id,code,name)VALUES\
           ('warehouse','company','branch','W1','Main warehouse'),\
           ('warehouse-two','company','branch-two','W2','Second warehouse'),\
           ('warehouse-foreign','foreign','foreign-branch','WF','Foreign warehouse');\
         INSERT INTO commerce_products(id,company_id,sku,name,price_minor,tracking_mode)VALUES\
           ('product','company','P1','Tracked product',2500,'lot'),\
           ('untracked','company','U1','Untracked product',1000,'none'),\
           ('product-foreign','foreign','PF','Foreign product',900,'none');\
         INSERT INTO commerce_stock(warehouse_id,product_id,quantity_milli,value_minor)VALUES\
           ('warehouse','product',3000,3000),\
           ('warehouse-two','product',4000,4000),\
           ('warehouse','untracked',7000,7000),\
           ('warehouse-foreign','product-foreign',9000,9000);\
         INSERT INTO inventory_lots(id,company_id,product_id,tracking_mode,lot_code,expiry_date,created_by,created_at)VALUES\
           ('lot-a','company','product','lot','L-A','2027-01-01','maker',0),\
           ('lot-b','company','product','lot','L-B',NULL,'maker',0);\
         INSERT INTO inventory_lot_balances(lot_id,warehouse_id,quantity_milli,value_minor)VALUES\
           ('lot-a','warehouse',2000,2000),\
           ('lot-b','warehouse',1000,1000),\
           ('lot-a','warehouse-two',4000,4000);\
         INSERT INTO inventory_quality_holds(id,company_id,branch_id,warehouse_id,product_id,reason,due_date,status,created_by,lot_id,held_quantity_milli,version,created_at,updated_at,quantity_scope)VALUES\
           ('hold-b','company','branch','warehouse','product','Packaging review','2026-11-10','held','inspector','lot-b',1000,1,0,0,'partial');\
         INSERT INTO inventory_counts(id,company_id,branch_id,warehouse_id,number,count_date,reason,status,version,net_value_minor,created_by,prepared_by,created_at,updated_at)VALUES\
           ('count-draft','company','branch','warehouse','CNT-1','2026-11-04','Cycle count','draft',2,0,'maker','maker',0,0),\
           ('count-two','company','branch-two','warehouse-two','CNT-3','2026-11-02','Second branch count','draft',1,0,'maker','maker',0,0);\
         INSERT INTO pos_stock_moves(id,company_id,warehouse_id,product_id,source_id,source_number,kind,quantity_milli,value_minor,movement_date,created_at)VALUES\
           ('move-sale','company','warehouse','product','source-move-sale','NUMBER-move-sale','sale',1000,100,'2026-11-04',100),\
           ('move-return','company','warehouse','product','source-move-return','NUMBER-move-return','return',1000,100,'2026-11-04',200),\
           ('move-kitchen','company','warehouse-two','product','source-move-kitchen','NUMBER-move-kitchen','kitchen',1000,100,'2026-11-04',300),\
           ('move-foreign','foreign','warehouse-foreign','product-foreign','source-move-foreign','NUMBER-move-foreign','sale',1000,100,'2026-11-04',400);\
         INSERT INTO inventory_reorder_policies(id,company_id,warehouse_id,product_id,current_reorder_point_milli,proposed_reorder_point_milli,requested_by,version,created_at,updated_at)VALUES\
           ('policy-1','company','warehouse','product',1000,2000,'maker',1,0,0),\
           ('policy-foreign','foreign','warehouse-foreign','product-foreign',3000,4000,'maker',1,0,0);",
    )
    .execute(pool.raw())
    .await
    .unwrap();
}

async fn availability_rows(
    pool: &DatabasePool,
    company: &str,
    branch: Option<&str>,
) -> Result<Vec<AvailabilityRow>, PgTransactionError<BusinessError>> {
    let company = company.to_owned();
    let branch = branch.map(str::to_owned);
    PgUnitOfWork::new(pool.clone())
        .run::<Vec<AvailabilityRow>, BusinessError, _>(
            TransactionOptions::default(),
            move |connection| {
                let company = company.clone();
                let branch = branch.clone();
                Box::pin(async move {
                    lock_availability_sources(connection).await?;
                    read_availability(connection, &company, branch.as_deref()).await
                })
            },
        )
        .await
}

async fn movement_rows(
    pool: &DatabasePool,
    company: &str,
    branch: Option<&str>,
    cursor: Option<&str>,
) -> Result<(Vec<MovementRow>, Option<String>), PgTransactionError<BusinessError>> {
    let company = company.to_owned();
    let branch = branch.map(str::to_owned);
    let cursor = cursor.map(str::to_owned);
    PgUnitOfWork::new(pool.clone())
        .run::<(Vec<MovementRow>, Option<String>), BusinessError, _>(
            TransactionOptions::default(),
            move |connection| {
                let company = company.clone();
                let branch = branch.clone();
                let cursor = cursor.clone();
                Box::pin(async move {
                    lock_movement_sources(connection).await?;
                    read_movements(connection, &company, branch.as_deref(), cursor.as_deref())
                        .await
                })
            },
        )
        .await
}

async fn register_value(
    pool: &DatabasePool,
    company: &str,
    branch: Option<&str>,
) -> Result<StockRegister, PgTransactionError<BusinessError>> {
    let company = company.to_owned();
    let branch = branch.map(str::to_owned);
    PgUnitOfWork::new(pool.clone())
        .run::<StockRegister, BusinessError, _>(
            TransactionOptions::default(),
            move |connection| {
                let company = company.clone();
                let branch = branch.clone();
                Box::pin(async move {
                    lock_stock_register_sources(connection).await?;
                    read_stock_register(connection, &company, branch.as_deref()).await
                })
            },
        )
        .await
}

fn reorder_actor(
    company: &str,
    branch: Option<&str>,
    department: Option<&str>,
    has_inventory_read: bool,
) -> ReorderReadActor {
    ReorderReadActor {
        company_id: company.to_owned(),
        branch_id: branch.map(str::to_owned),
        department_id: department.map(str::to_owned),
        has_inventory_read,
    }
}

async fn reorder_rows(
    pool: &DatabasePool,
    actor: ReorderReadActor,
) -> Result<Vec<Value>, PgTransactionError<BusinessError>> {
    PgUnitOfWork::new(pool.clone())
        .run::<Vec<Value>, BusinessError, _>(
            TransactionOptions::default(),
            move |connection| {
                let current = actor.clone();
                Box::pin(async move {
                    read_reorder_policies_pg(connection, &current).await
                })
            },
        )
        .await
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
        assert_eq!(admin_options.get_port(), 5432);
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
        let name = format!("erpx_dev_rust_invexit_{token}");
        let lease = format!("erpx-rust-inventory-exit-test:{token}");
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

#[test]
fn availability_read_allowed_denied_missing_and_reread() {
    with_database(|pool| {
        Box::pin(async move {
            setup(&pool).await;
            let rows = availability_rows(&pool, "company", None).await.unwrap();
            assert_eq!(rows.len(), 3);
            let main = rows
                .iter()
                .find(|row| row.warehouse_id == "warehouse" && row.product_id == "product")
                .unwrap();
            assert_eq!(main.sku, "P1");
            assert_eq!(main.warehouse_name, "Main warehouse");
            assert_eq!(main.quantity_milli, 3_000);
            assert_eq!(main.reserved_milli, 0);
            assert_eq!(main.quarantined_milli, 1_000);
            assert_eq!(main.in_transit_milli, 0);
            assert_eq!(main.value_minor, 3_000);
            assert_eq!(main.available_milli, 2_000);
            let second = rows
                .iter()
                .find(|row| row.warehouse_id == "warehouse-two")
                .unwrap();
            assert_eq!(second.available_milli, 4_000);
            let untracked = rows
                .iter()
                .find(|row| row.product_id == "untracked")
                .unwrap();
            assert_eq!(untracked.available_milli, 7_000);
            let version = main.version;
            let reread = availability_rows(&pool, "company", None).await.unwrap();
            assert_eq!(reread, rows);
            let scoped = availability_rows(&pool, "company", Some("branch-two"))
                .await
                .unwrap();
            assert_eq!(scoped.len(), 1);
            assert_eq!(scoped[0].warehouse_id, "warehouse-two");
            let foreign = availability_rows(&pool, "foreign", None).await.unwrap();
            assert_eq!(foreign.len(), 1);
            assert_eq!(foreign[0].product_id, "product-foreign");
            assert_eq!(foreign[0].quantity_milli, 9_000);
            assert!(availability_rows(&pool, "ghost", None)
                .await
                .unwrap()
                .is_empty());
            denied(
                availability_rows(&pool, "", None).await,
                FailureKind::Unavailable,
                "INVENTORY_AVAILABILITY_INVALID",
            );
            let mut loose = pool.raw().acquire().await.unwrap();
            denied_persistence(
                read_availability(&mut loose, "company", None).await,
                "INVENTORY_OWNER_TRANSACTION_REQUIRED",
            );
            let mut tx = pool.raw().begin().await.unwrap();
            sqlx::raw_sql(
                "UPDATE inventory_lot_balances SET quantity_milli=2500,value_minor=2500 WHERE lot_id='lot-a' AND warehouse_id='warehouse';\
                 UPDATE commerce_stock SET quantity_milli=3500,value_minor=3500,version=version+1 WHERE warehouse_id='warehouse' AND product_id='product'",
            )
            .execute(&mut *tx)
            .await
            .unwrap();
            tx.commit().await.unwrap();
            let after = availability_rows(&pool, "company", None).await.unwrap();
            let main_after = after
                .iter()
                .find(|row| row.warehouse_id == "warehouse" && row.product_id == "product")
                .unwrap();
            assert_eq!(main_after.quantity_milli, 3_500);
            assert_eq!(main_after.available_milli, 2_500);
            assert_eq!(main_after.version, version + 1);
            assert_eq!(
                after.iter().find(|row| row.warehouse_id == "warehouse-two"),
                rows.iter().find(|row| row.warehouse_id == "warehouse-two")
            );
        })
    });
}

#[test]
fn movements_read_allowed_denied_missing_and_reread() {
    with_database(|pool| {
        Box::pin(async move {
            setup(&pool).await;
            let (rows, next) = movement_rows(&pool, "company", None, None).await.unwrap();
            assert_eq!(
                rows.iter().map(|row| row.id.as_str()).collect::<Vec<_>>(),
                vec!["move-kitchen", "move-return", "move-sale"]
            );
            assert_eq!(rows[0].warehouse_id, "warehouse-two");
            assert_eq!(rows[0].sku, "P1");
            assert_eq!(rows[0].quantity_milli, 1_000);
            assert_eq!(rows[0].value_minor, 100);
            assert_eq!(rows[2].order_number, "NUMBER-move-sale");
            assert_eq!(next, None);
            let reread = movement_rows(&pool, "company", None, None).await.unwrap();
            assert_eq!(reread.0, rows);
            assert_eq!(reread.1, None);
            let scoped = movement_rows(&pool, "company", Some("branch-two"), None)
                .await
                .unwrap();
            assert_eq!(scoped.0.len(), 1);
            assert_eq!(scoped.0[0].id, "move-kitchen");
            let foreign = movement_rows(&pool, "foreign", None, None).await.unwrap();
            assert_eq!(foreign.0.len(), 1);
            assert_eq!(foreign.0[0].id, "move-foreign");
            assert_eq!(foreign.1, None);
            let ghost = movement_rows(&pool, "ghost", None, None).await.unwrap();
            assert!(ghost.0.is_empty());
            assert_eq!(ghost.1, None);
            let tail = movement_rows(
                &pool,
                "company",
                None,
                Some(&encode_cursor(100, "move-sale")),
            )
            .await
            .unwrap();
            assert!(tail.0.is_empty());
            assert_eq!(tail.1, None);
            denied(
                movement_rows(&pool, "", None, None).await,
                FailureKind::Unavailable,
                "INVENTORY_MOVEMENT_INVALID",
            );
            denied(
                movement_rows(&pool, "company", None, Some("not-a-cursor")).await,
                FailureKind::InvalidInput,
                "INVENTORY_MOVEMENT_CURSOR_INVALID",
            );
            let mut reader = pool.raw().begin().await.unwrap();
            sqlx::query("SET TRANSACTION ISOLATION LEVEL READ COMMITTED")
                .execute(&mut *reader)
                .await
                .unwrap();
            denied_persistence(
                read_movements(&mut reader, "company", None, None).await,
                "INVENTORY_SERIALIZABLE_REQUIRED",
            );
            reader.rollback().await.unwrap();
            sqlx::query(
                "INSERT INTO pos_stock_moves(id,company_id,warehouse_id,product_id,source_id,source_number,kind,quantity_milli,value_minor,movement_date,created_at)VALUES('move-new','company','warehouse','product','source-move-new','NUMBER-move-new','sale',2500,250,'2026-11-05',400)",
            )
            .execute(pool.raw())
            .await
            .unwrap();
            let after = movement_rows(&pool, "company", None, None).await.unwrap();
            assert_eq!(after.0.len(), 4);
            assert_eq!(after.0[0].id, "move-new");
            assert_eq!(after.0[0].quantity_milli, 2_500);
            assert_eq!(after.0[1], rows[0]);
        })
    });
}

#[test]
fn stock_register_read_allowed_denied_missing_and_reread() {
    with_database(|pool| {
        Box::pin(async move {
            setup(&pool).await;
            let register = register_value(&pool, "company", None).await.unwrap();
            assert_eq!(register.currency, "THB");
            assert_eq!(register.stock.len(), 3);
            assert_eq!(register.lots.len(), 3);
            assert_eq!(register.counts.len(), 2);
            let main = register
                .stock
                .iter()
                .find(|row| row.warehouse_id == "warehouse" && row.product_id == "product")
                .unwrap();
            assert_eq!(main.quantity_milli, 3_000);
            assert_eq!(main.reserved_milli, 0);
            assert_eq!(main.quarantined_milli, 1_000);
            assert_eq!(main.available_milli, 2_000);
            assert_eq!(main.tracking_mode, "lot");
            let held = register.lots.iter().find(|lot| lot.id == "lot-b").unwrap();
            assert_eq!(held.quality_hold_milli, 1_000);
            assert_eq!(held.quality_status.as_deref(), Some("held"));
            assert_eq!(held.quantity_milli, 1_000);
            let draft = register
                .counts
                .iter()
                .find(|count| count.id == "count-draft")
                .unwrap();
            assert_eq!(draft.status, "draft");
            assert_eq!(draft.version, 2);
            assert!(!draft.initial_physical_source);
            assert_eq!(register.totals.tracked_quantity_milli, 7_000);
            assert_eq!(register.totals.tracked_value_minor, 7_000);
            assert_eq!(register.totals.lot_quantity_milli, 7_000);
            assert_eq!(register.totals.lot_value_minor, 7_000);
            assert!(register.totals.consistent);
            let reread = register_value(&pool, "company", None).await.unwrap();
            assert_eq!(reread, register);
            let scoped = register_value(&pool, "company", Some("branch-two"))
                .await
                .unwrap();
            assert_eq!(scoped.stock.len(), 1);
            assert_eq!(scoped.stock[0].warehouse_id, "warehouse-two");
            assert_eq!(scoped.lots.len(), 1);
            assert_eq!(scoped.counts.len(), 1);
            assert_eq!(scoped.counts[0].id, "count-two");
            let foreign = register_value(&pool, "foreign", None).await.unwrap();
            assert_eq!(foreign.currency, "THB");
            assert_eq!(foreign.stock.len(), 1);
            assert_eq!(foreign.stock[0].product_id, "product-foreign");
            assert!(foreign.lots.is_empty());
            assert!(foreign.counts.is_empty());
            let empty = register_value(&pool, "empty-co", None).await.unwrap();
            assert_eq!(empty.currency, "THB");
            assert!(empty.stock.is_empty());
            assert!(empty.lots.is_empty());
            assert!(empty.counts.is_empty());
            denied(
                register_value(&pool, "ghost", None).await,
                FailureKind::Unavailable,
                "INVENTORY_STOCK_REGISTER_CURRENCY_REQUIRED",
            );
            denied(
                register_value(&pool, "", None).await,
                FailureKind::Unavailable,
                "INVENTORY_STOCK_REGISTER_INVALID",
            );
            let mut loose = pool.raw().acquire().await.unwrap();
            denied_persistence(
                read_stock_register(&mut loose, "company", None).await,
                "INVENTORY_OWNER_TRANSACTION_REQUIRED",
            );
            let mut tx = pool.raw().begin().await.unwrap();
            sqlx::raw_sql(
                "UPDATE inventory_lot_balances SET quantity_milli=2200,value_minor=2200 WHERE lot_id='lot-a' AND warehouse_id='warehouse';\
                 UPDATE commerce_stock SET quantity_milli=3200,value_minor=3200 WHERE warehouse_id='warehouse' AND product_id='product'",
            )
            .execute(&mut *tx)
            .await
            .unwrap();
            tx.commit().await.unwrap();
            let after = register_value(&pool, "company", None).await.unwrap();
            let main_after = after
                .stock
                .iter()
                .find(|row| row.warehouse_id == "warehouse" && row.product_id == "product")
                .unwrap();
            assert_eq!(main_after.quantity_milli, 3_200);
            assert_eq!(main_after.available_milli, 2_200);
            assert_eq!(after.totals.tracked_quantity_milli, 7_200);
            assert_eq!(after.totals.lot_quantity_milli, 7_200);
            assert!(after.totals.consistent);
            let lot_after = after.lots.iter().find(|lot| lot.id == "lot-a" && lot.warehouse_id == "warehouse").unwrap();
            assert_eq!(lot_after.quantity_milli, 2_200);
            assert_eq!(
                after.lots.iter().find(|lot| lot.id == "lot-b"),
                register.lots.iter().find(|lot| lot.id == "lot-b")
            );
            assert_eq!(after.counts, register.counts);
        })
    });
}

#[test]
fn reorder_read_allowed_denied_missing_and_reread() {
    with_database(|pool| {
        Box::pin(async move {
            setup(&pool).await;
            let granted = reorder_actor("company", None, None, true);
            let rows = reorder_rows(&pool, granted.clone()).await.unwrap();
            assert_eq!(rows.len(), 1);
            assert_eq!(rows[0]["id"], "policy-1");
            assert_eq!(rows[0]["company_id"], "company");
            assert_eq!(rows[0]["warehouse_id"], "warehouse");
            assert_eq!(rows[0]["product_id"], "product");
            assert_eq!(rows[0]["current_reorder_point_milli"], "1000");
            assert_eq!(rows[0]["proposed_reorder_point_milli"], "2000");
            assert_eq!(rows[0]["warehouse_name"], "Main warehouse");
            assert_eq!(rows[0]["branch_id"], "branch");
            assert_eq!(rows[0]["sku"], "P1");
            assert_eq!(rows[0]["product_name"], "Tracked product");
            let reread = reorder_rows(&pool, granted.clone()).await.unwrap();
            assert_eq!(reread, rows);
            let foreign = reorder_rows(
                &pool,
                reorder_actor("foreign", None, None, true),
            )
            .await
            .unwrap();
            assert_eq!(foreign.len(), 1);
            assert_eq!(foreign[0]["id"], "policy-foreign");
            assert_eq!(foreign[0]["company_id"], "foreign");
            assert!(reorder_rows(
                &pool,
                reorder_actor("company", Some("branch-two"), None, true),
            )
            .await
            .unwrap()
            .is_empty());
            assert!(reorder_rows(&pool, reorder_actor("ghost", None, None, true))
                .await
                .unwrap()
                .is_empty());
            denied(
                reorder_rows(&pool, reorder_actor("company", None, None, false)).await,
                FailureKind::Forbidden,
                "INVENTORY_FORBIDDEN",
            );
            denied(
                reorder_rows(
                    &pool,
                    reorder_actor("company", None, Some("department-1"), true),
                )
                .await,
                FailureKind::Forbidden,
                "INVENTORY_SCOPE_REQUIRED",
            );
            denied(
                reorder_rows(&pool, reorder_actor("bad company", None, None, true)).await,
                FailureKind::InvalidInput,
                "INVENTORY_REORDER_READ_REQUEST_INVALID",
            );
            denied(
                reorder_rows(&pool, reorder_actor("", None, None, true)).await,
                FailureKind::InvalidInput,
                "INVENTORY_REORDER_READ_REQUEST_INVALID",
            );
            sqlx::query("UPDATE commerce_products SET name='Tracked product renamed' WHERE id='product'")
                .execute(pool.raw())
                .await
                .unwrap();
            let after = reorder_rows(&pool, granted).await.unwrap();
            assert_eq!(after.len(), 1);
            assert_eq!(after[0]["product_name"], "Tracked product renamed");
            assert_eq!(after[0]["id"], "policy-1");
            assert_eq!(after[0]["current_reorder_point_milli"], "1000");
            assert_eq!(after[0]["warehouse_name"], "Main warehouse");
        })
    });
}
