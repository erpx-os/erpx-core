//! Native POS workspace/day reads on migrated PostgreSQL.
//! These tests prove owner SQL, Company/branch isolation, the retained tab
//! gates, bounded pages, serializable transaction guards, rollback and
//! persisted readback. They do not prove a Next/browser journey, the retained
//! history pagination/report/accounting reads, provider effects or composition
//! mounting.
use erpx_platform_runtime_server::public::postgres::{
    DatabaseConfig, DatabasePool, MigrationTrack, PgTransactionError, PgUnitOfWork, PoolLimits,
    TransactionOptions, connect_pool, load_migrations, migrate_database,
};
use erpx_platform_shared_server::public::{
    BusinessError, CompanyId, FailureKind, RecordId, TimestampMillis,
};
use erpx_pos_server::public::read::{
    PgPosWorkspaceRead, PosReadActor, PosRegisterHotelFact, PosWorkspace,
    PosWorkspaceEntitlements, PosWorkspaceQuery, PosWorkspaceRepository, PosWorkspaceTab,
    pos_workspace,
};
use sqlx::{AssertSqlSafe, Connection, PgConnection, Row, postgres::PgConnectOptions};
use std::{
    str::FromStr,
    sync::atomic::{AtomicU64, Ordering},
    time::Duration,
};

const NOW: TimestampMillis = TimestampMillis::new(1_800_000_000_000);
const BUSINESS_DATE: &str = "2027-01-15";

fn business(error: PgTransactionError<BusinessError>) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        other => panic!("expected an owner business failure, got {other:?}"),
    }
}

fn actor(company: &str, branch: Option<&str>) -> PosReadActor {
    PosReadActor {
        user_id: "cashier".into(),
        company_id: CompanyId::new(company).unwrap(),
        branch_id: branch.map(|value| RecordId::new(value).unwrap()),
        department_id: None,
        permissions: vec!["pos.read".into(), "pos.reports".into()],
        modules: vec!["pos".into()],
        expires_at: NOW.get() + 60_000,
    }
}

async fn migrate(pool: &DatabasePool) {
    let root =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../migrations/postgres");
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
        "INSERT INTO organization_nodes(id,kind,slug,display_name,parent_id,company_id,branch_id,status,hierarchy_revision) VALUES \
         ('company','company','company','Company',NULL,'company',NULL,'active',1),\
         ('branch','branch','branch','Branch',NULL,'company',NULL,'active',1),\
         ('branch-b','branch','branch-b','Branch B',NULL,'company',NULL,'active',1),\
         ('foreign','company','foreign','Foreign',NULL,'foreign',NULL,'active',1),\
         ('foreign-branch','branch','foreign-branch','Foreign branch',NULL,'foreign',NULL,'active',1);\
         INSERT INTO commerce_warehouses(id,company_id,branch_id,code,name,status,version) VALUES \
         ('warehouse','company','branch','WH','Warehouse','active',1),\
         ('warehouse-b','company','branch-b','WHB','Warehouse B','active',1),\
         ('warehouse-f','foreign','foreign-branch','WHF','Foreign warehouse','active',1);\
         INSERT INTO commerce_products(id,company_id,sku,name,unit,price_minor,tax_bps,status,version) VALUES \
         ('product','company','P1','Coffee','each',50000,700,'active',1),\
         ('product-f','foreign','P1','Foreign coffee','each',50000,700,'active',1);\
         INSERT INTO pos_settings(company_id,enabled,currency,timezone,cashier_discount_bps,accounts_json,version) VALUES \
         ('company',true,'THB','Asia/Bangkok',500,'{}',3),\
         ('foreign',true,'USD','Asia/Bangkok',0,'{}',1);\
         INSERT INTO pos_registers(id,company_id,branch_id,warehouse_id,name,mode,active,version) VALUES \
         ('register','company','branch','warehouse','Retail','retail',true,1),\
         ('register-b','company','branch-b','warehouse-b','Retail B','retail',true,1),\
         ('register-f','foreign','foreign-branch','warehouse-f','Foreign','retail',true,1);\
         INSERT INTO pos_shifts(id,register_id,company_id,branch_id,opened_by,opened_at,opening_minor,state,version,business_date) VALUES \
         ('shift-1','register','company','branch','cashier',1700000000000,100000,'open',2,'2027-01-15'),\
         ('shift-closed','register','company','branch','cashier',1690000000000,50000,'closed',4,'2027-01-14'),\
         ('shift-b','register-b','company','branch-b','cashier',1700000000000,200000,'open',1,'2027-01-15'),\
         ('shift-f','register-f','foreign','foreign-branch','cashier',1700000000000,300000,'open',1,'2027-01-15');\
         INSERT INTO pos_cash_movements(id,shift_id,amount_minor,reason,created_by,approved_by,created_at) VALUES \
         ('movement-pending','shift-1',50000,'Opening float top-up','cashier',NULL,1700000100000),\
         ('movement-approved','shift-1',30000,'Approved payout','cashier','reviewer',1700000200000),\
         ('movement-b','shift-b',70000,'Branch B top-up','cashier',NULL,1700000300000),\
         ('movement-f','shift-f',90000,'Foreign top-up','cashier',NULL,1700000400000);\
         INSERT INTO pos_fulfillments(id,company_id,branch_id,warehouse_id,product_id,quantity_milli,kind,station,recipe_json,accounts_json,currency,business_date,state,created_at) VALUES \
         ('fulfillment','company','branch','warehouse','product',2000,'stock','Kitchen','[]','{}','THB','2027-01-15','delivered',1700000500000),\
         ('fulfillment-f','foreign','foreign-branch','warehouse-f','product-f',2000,'stock','Kitchen','[]','{}','USD','2027-01-15','delivered',1700000500000);\
         INSERT INTO pos_sales(id,company_id,branch_id,register_id,shift_id,number,currency,business_date,state,subtotal_minor,tax_minor,discount_minor,total_minor,created_by,created_at,updated_at,accounts_json,issuer_json,version) VALUES \
         ('sale-completed','company','branch','register','shift-1','POS-0001','THB','2027-01-15','completed',100000,7000,0,107000,'cashier',1700000600000,1700000600000,'{}','{}',4),\
         ('sale-open','company','branch','register','shift-1','POS-0002','THB','2027-01-15','open',20000,1400,0,21400,'cashier',1700000700000,1700000700000,'{}','{}',1),\
         ('sale-b','company','branch-b','register-b','shift-b','POS-0003','THB','2027-01-15','completed',30000,2100,0,32100,'cashier',1700000800000,1700000800000,'{}','{}',2),\
         ('sale-f','foreign','foreign-branch','register-f','shift-f','POS-0004','USD','2027-01-15','completed',40000,0,0,40000,'cashier',1700000900000,1700000900000,'{}','{}',1);\
         INSERT INTO pos_lines(id,sale_id,fulfillment_id,product_id,name,quantity_milli,price_minor,tax_bps,tax_inclusive,discount_minor,subtotal_minor,tax_minor,modifiers_json,returned_milli,refunded_minor) VALUES \
         ('line','sale-completed','fulfillment','product','Coffee',2000,50000,700,false,0,100000,7000,'[]',0,0),\
         ('line-f','sale-f','fulfillment-f','product-f','Foreign coffee',2000,50000,0,false,0,40000,0,'[]',0,0);\
         INSERT INTO pos_payments(id,sale_id,company_id,method,amount_minor,tendered_minor,reference,state,created_by,created_at,updated_at,version,provider_received_at) VALUES \
         ('payment-cash','sale-completed','company','cash',107000,120000,'','succeeded','cashier',1700001000000,1700001000000,1,NULL),\
         ('payment-transfer','sale-completed','company','transfer',20000,20000,'REF-1','pending','cashier',1700001100000,1700001100000,1,1700001200000),\
         ('payment-f','sale-f','foreign','cash',40000,40000,'','succeeded','cashier',1700001000000,1700001000000,1,NULL);\
         INSERT INTO pos_day_closes(id,company_id,branch_id,business_date,currency,state,snapshot_json,source_digest,prepared_by,prepared_at,version,confirmed_by,confirmed_at) VALUES \
         ('day','company','branch','2027-01-15','THB','prepared','{}','digest','cashier',1700001300000,1,NULL,NULL),\
         ('day-old','company','branch','2027-01-14','THB','confirmed','{}','digest-old','cashier',1690000000000,2,'reviewer',1690000001000),\
         ('day-f','foreign','foreign-branch','2027-01-15','USD','prepared','{}','digest-f','cashier',1700001300000,1,NULL,NULL);",
    )
    .execute(pool.raw())
    .await
    .unwrap();
}

async fn count(pool: &DatabasePool, table: &str, filter: &str) -> i64 {
    let sql = format!("SELECT count(*) FROM {table} WHERE {filter}");
    sqlx::query_scalar(AssertSqlSafe(sql))
        .fetch_one(pool.raw())
        .await
        .unwrap()
}

async fn read(
    pool: &DatabasePool,
    actor: PosReadActor,
    query: PosWorkspaceQuery,
) -> Result<PosWorkspace, PgTransactionError<BusinessError>> {
    PgUnitOfWork::new(pool.clone())
        .run(TransactionOptions::default(), move |connection| {
            let actor = actor.clone();
            let query = query.clone();
            Box::pin(async move {
                let mut repository = PgPosWorkspaceRead::new(connection);
                pos_workspace(
                    &actor,
                    &query,
                    &PosWorkspaceEntitlements::default(),
                    &mut repository,
                    NOW,
                )
                .await
            })
        })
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
        let name = format!("erpx_dev_rust_{token}");
        let lease = format!("erpx-rust-test:{token}");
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
fn reads_the_current_branch_workspace_without_writing_owner_rows() {
    with_database(|pool| {
        Box::pin(async move {
            setup(&pool).await;
            let workspace = read(
                &pool,
                actor("company", Some("branch")),
                PosWorkspaceQuery::default(),
            )
            .await
            .unwrap();
            assert_eq!(workspace.business_date, BUSINESS_DATE);
            assert_eq!(
                workspace
                    .registers
                    .iter()
                    .map(|row| row.id.as_str())
                    .collect::<Vec<_>>(),
                vec!["register"]
            );
            assert_eq!(workspace.registers[0].warehouse_name, "Warehouse");
            let settings = workspace.settings.as_ref().unwrap();
            assert_eq!(settings.currency, "THB");
            assert_eq!(settings.cashier_discount_bps, 500);
            assert_eq!(settings.version, 3);

            assert_eq!(
                workspace
                    .shifts
                    .iter()
                    .map(|row| row.id.as_str())
                    .collect::<Vec<_>>(),
                vec!["shift-1", "shift-closed"]
            );
            let open = &workspace.shifts[0];
            assert_eq!(open.state, "open");
            // 100000 opening + 107000 succeeded cash payment + 30000 approved
            // movement; the pending 50000 movement and the pending transfer are
            // excluded exactly like the retained `readPosPayments1` aggregate.
            assert_eq!(open.cash_expected_minor, 237_000);
            assert_eq!(open.register_name, "Retail");
            assert_eq!(workspace.shifts[1].state, "closed");

            assert_eq!(
                workspace
                    .cash_movements
                    .iter()
                    .map(|row| row.id.as_str())
                    .collect::<Vec<_>>(),
                vec!["movement-approved", "movement-pending"]
            );
            assert_eq!(workspace.cash_summary.pending_count, 1);
            assert_eq!(workspace.cash_summary.pending_minor, 50_000);
            assert_eq!(workspace.cash_summary.approved_count, 1);
            assert_eq!(workspace.cash_summary.approved_minor, 30_000);

            assert_eq!(workspace.day.state, "prepared");
            assert_eq!(
                workspace.day.close.as_ref().map(|close| close.id.as_str()),
                Some("day")
            );
            assert_eq!(
                workspace
                    .sales
                    .iter()
                    .map(|row| row.id.as_str())
                    .collect::<Vec<_>>(),
                vec!["sale-open", "sale-completed"]
            );
            assert_eq!(workspace.sales[1].number, "POS-0001");
            assert_eq!(workspace.sales[1].total_minor, 107_000);
            assert!(workspace.sale.is_none());
            assert!(workspace.lines.is_empty());
            assert!(workspace.payments.is_empty());
            assert_eq!(workspace.permissions.get("pos.read"), Some(&true));
            assert_eq!(workspace.permissions.get("finance.write"), Some(&false));

            assert_eq!(count(&pool, "pos_sales", "company_id='company'").await, 3);
            assert_eq!(
                count(&pool, "pos_cash_movements", "id LIKE 'movement%'").await,
                4
            );
            assert_eq!(
                count(&pool, "pos_day_closes", "company_id='company'").await,
                2
            );
        })
    });
}

#[test]
fn company_wide_read_excludes_foreign_company() {
    with_database(|pool| {
        Box::pin(async move {
            setup(&pool).await;
            let workspace = read(&pool, actor("company", None), PosWorkspaceQuery::default())
                .await
                .unwrap();
            assert_eq!(
                workspace
                    .registers
                    .iter()
                    .map(|row| row.id.as_str())
                    .collect::<Vec<_>>(),
                vec!["register", "register-b"]
            );
            assert!(
                workspace
                    .sales
                    .iter()
                    .all(|row| row.company_id == "company")
            );
            assert_eq!(workspace.sales.len(), 3);
            assert_eq!(workspace.shifts.len(), 3);
            // A Company-wide context has no single branch day close.
            assert_eq!(workspace.day.state, "open");
            assert!(workspace.day.close.is_none());

            let foreign = read(
                &pool,
                actor("foreign", Some("foreign-branch")),
                PosWorkspaceQuery::default(),
            )
            .await
            .unwrap();
            assert_eq!(foreign.registers.len(), 1);
            assert_eq!(foreign.registers[0].id, "register-f");
            assert_eq!(foreign.settings.as_ref().unwrap().currency, "USD");
            assert_eq!(
                foreign
                    .sales
                    .iter()
                    .map(|row| row.id.as_str())
                    .collect::<Vec<_>>(),
                vec!["sale-f"]
            );
            assert_eq!(foreign.shifts[0].id, "shift-f");
            assert_eq!(foreign.day.state, "prepared");
        })
    });
}

#[test]
fn retained_tab_gates_keep_the_same_lists() {
    with_database(|pool| {
        Box::pin(async move {
            setup(&pool).await;
            let shifts = read(
                &pool,
                actor("company", Some("branch")),
                PosWorkspaceQuery {
                    tab: Some(PosWorkspaceTab::Shifts),
                    ..PosWorkspaceQuery::default()
                },
            )
            .await
            .unwrap();
            assert!(shifts.sales.is_empty());
            assert_eq!(shifts.cash_movements.len(), 2);
            assert_eq!(shifts.shifts.len(), 2);

            let sale = read(
                &pool,
                actor("company", Some("branch")),
                PosWorkspaceQuery {
                    tab: Some(PosWorkspaceTab::Sale),
                    ..PosWorkspaceQuery::default()
                },
            )
            .await
            .unwrap();
            assert_eq!(sale.sales.len(), 2);
            assert!(sale.cash_movements.is_empty());
            assert_eq!(sale.cash_summary.pending_count, 0);

            let reports = read(
                &pool,
                actor("company", Some("branch")),
                PosWorkspaceQuery {
                    tab: Some(PosWorkspaceTab::Reports),
                    ..PosWorkspaceQuery::default()
                },
            )
            .await
            .unwrap();
            assert!(reports.sales.is_empty());
            assert!(reports.shifts.is_empty());
            assert!(reports.cash_movements.is_empty());
            assert_eq!(reports.registers.len(), 1);
            assert_eq!(reports.day.state, "prepared");
        })
    });
}

#[test]
fn selected_sale_detail_is_scoped_and_bounded() {
    with_database(|pool| {
        Box::pin(async move {
            setup(&pool).await;
            let detail = read(
                &pool,
                actor("company", Some("branch")),
                PosWorkspaceQuery {
                    sale_id: Some("sale-completed".into()),
                    ..PosWorkspaceQuery::default()
                },
            )
            .await
            .unwrap();
            assert_eq!(detail.sale.as_ref().unwrap().id, "sale-completed");
            assert_eq!(detail.lines.len(), 1);
            assert_eq!(detail.lines[0].fulfillment_state, "delivered");
            assert_eq!(detail.lines[0].quantity_milli, 2_000);
            assert_eq!(
                detail
                    .payments
                    .iter()
                    .map(|row| (row.method.as_str(), row.state.as_str()))
                    .collect::<Vec<_>>(),
                vec![("cash", "succeeded"), ("transfer", "pending")]
            );
            assert!(!detail.payments[0].provider_confirmed);
            assert!(detail.payments[1].provider_confirmed);

            for (company, branch, sale) in [
                ("company", Some("branch"), "sale-b"),
                ("company", Some("branch"), "missing"),
                ("foreign", Some("foreign-branch"), "sale-completed"),
            ] {
                let error = business(
                    read(
                        &pool,
                        actor(company, branch),
                        PosWorkspaceQuery {
                            sale_id: Some(sale.into()),
                            ..PosWorkspaceQuery::default()
                        },
                    )
                    .await
                    .unwrap_err(),
                );
                assert_eq!(error.kind, FailureKind::NotFound);
                assert_eq!(error.code, "POS_NOT_FOUND");
            }

            let page = read(
                &pool,
                actor("company", Some("branch")),
                PosWorkspaceQuery {
                    limit: 1,
                    ..PosWorkspaceQuery::default()
                },
            )
            .await
            .unwrap();
            assert_eq!(page.sales.len(), 1);
            assert_eq!(page.sales[0].id, "sale-open");

            let searched = read(
                &pool,
                actor("company", Some("branch")),
                PosWorkspaceQuery {
                    search: "POS-0001".into(),
                    ..PosWorkspaceQuery::default()
                },
            )
            .await
            .unwrap();
            assert_eq!(
                searched
                    .sales
                    .iter()
                    .map(|row| row.id.as_str())
                    .collect::<Vec<_>>(),
                vec!["sale-completed"]
            );
        })
    });
}

#[test]
fn read_requires_a_serializable_caller_transaction() {
    with_database(|pool| {
        Box::pin(async move {
            setup(&pool).await;
            let mut connection = pool.raw().acquire().await.unwrap();
            let error = PgPosWorkspaceRead::new(&mut connection)
                .workspace(
                    &actor("company", Some("branch")),
                    &PosWorkspaceQuery::default(),
                    BUSINESS_DATE,
                )
                .await
                .unwrap_err();
            match error {
                PgTransactionError::Persistence(error) => {
                    assert_eq!(error.code, "POS_WORKSPACE_TRANSACTION_REQUIRED")
                }
                other => panic!("expected a transaction guard, got {other:?}"),
            }
            drop(connection);

            let mut connection = pool.raw().acquire().await.unwrap();
            let mut transaction = connection
                .begin_with("BEGIN ISOLATION LEVEL READ COMMITTED")
                .await
                .unwrap();
            let error = PgPosWorkspaceRead::new(&mut transaction)
                .workspace(
                    &actor("company", Some("branch")),
                    &PosWorkspaceQuery::default(),
                    BUSINESS_DATE,
                )
                .await
                .unwrap_err();
            match error {
                PgTransactionError::Persistence(error) => {
                    assert_eq!(error.code, "POS_WORKSPACE_SERIALIZABLE_REQUIRED")
                }
                other => panic!("expected a serializable guard, got {other:?}"),
            }
            transaction.rollback().await.unwrap();
        })
    });
}

#[test]
fn policy_denial_and_rollback_leave_only_persisted_source_rows() {
    with_database(|pool| {
        Box::pin(async move {
            setup(&pool).await;
            let mut denied = actor("company", Some("branch"));
            denied.permissions.clear();
            match read(&pool, denied, PosWorkspaceQuery::default()).await {
                Err(PgTransactionError::Business(error)) => {
                    assert_eq!(error.kind, FailureKind::Forbidden);
                    assert_eq!(error.code, "PERMISSION_REQUIRED");
                }
                other => panic!("expected the policy failure, got {other:?}"),
            }

            let result = PgUnitOfWork::new(pool.clone())
                .run::<(), BusinessError, _>(TransactionOptions::default(), |connection| {
                    Box::pin(async move {
                        sqlx::raw_sql(
                            "INSERT INTO pos_cash_movements(id,shift_id,amount_minor,reason,created_by,approved_by,created_at) \
                             VALUES('movement-uncommitted','shift-1',1000,'Uncommitted','cashier',NULL,1700001400000);",
                        )
                        .execute(&mut *connection)
                        .await?;
                        let mut repository = PgPosWorkspaceRead::new(connection);
                        let current = pos_workspace(
                            &actor("company", Some("branch")),
                            &PosWorkspaceQuery::default(),
                            &PosWorkspaceEntitlements::default(),
                            &mut repository,
                            NOW,
                        )
                        .await?;
                        assert!(
                            current
                                .cash_movements
                                .iter()
                                .any(|row| row.id == "movement-uncommitted")
                        );
                        Err(BusinessError::new(
                            FailureKind::Unavailable,
                            "POS_TEST_LATE_FAILURE",
                            "Late failure after the owner read.",
                        )
                        .into())
                    })
                })
                .await;
            match result {
                Err(PgTransactionError::Business(error)) => {
                    assert_eq!(error.code, "POS_TEST_LATE_FAILURE")
                }
                other => panic!("expected the controlled late failure, got {other:?}"),
            }

            assert_eq!(
                count(&pool, "pos_cash_movements", "id='movement-uncommitted'").await,
                0
            );
            let readback = read(
                &pool,
                actor("company", Some("branch")),
                PosWorkspaceQuery::default(),
            )
            .await
            .unwrap();
            assert_eq!(readback.cash_movements.len(), 2);
            assert_eq!(readback.sales.len(), 2);
            assert_eq!(readback.cash_summary.approved_minor, 30_000);
        })
    });
}

#[test]
fn company_timezone_drives_workspace_and_commands_across_dst() {
    use erpx_pos_server::public::commands::{PgPosCommandRepository, PosCommandRepository};
    with_database(|pool| {
        Box::pin(async move {
            setup(&pool).await;
            let company = CompanyId::new("company").unwrap();
            // Los Angeles starts DST on March 8 and ends it on November 1 in 2026.
            // Include local midnight on both sides: a fixed UTC offset fails these.
            let cases = [
                ("America/Los_Angeles", 1772956799999_i64, "2026-03-07"),
                ("America/Los_Angeles", 1772956800000_i64, "2026-03-08"),
                ("America/Los_Angeles", 1772963999999_i64, "2026-03-08"),
                ("America/Los_Angeles", 1772964000000_i64, "2026-03-08"),
                ("America/Los_Angeles", 1773039599999_i64, "2026-03-08"),
                ("America/Los_Angeles", 1773039600000_i64, "2026-03-09"),
                ("America/Los_Angeles", 1793516399999_i64, "2026-10-31"),
                ("America/Los_Angeles", 1793516400000_i64, "2026-11-01"),
                ("America/Los_Angeles", 1793523599999_i64, "2026-11-01"),
                ("America/Los_Angeles", 1793523600000_i64, "2026-11-01"),
                ("America/Los_Angeles", 1793606399999_i64, "2026-11-01"),
                ("America/Los_Angeles", 1793606400000_i64, "2026-11-02"),
                ("Asia/Bangkok", 1772956800000_i64, "2026-03-08"),
                ("UTC", 1772956800000_i64, "2026-03-08"),
            ];
            for (zone, instant, expected) in cases {
                sqlx::query("UPDATE pos_settings SET timezone=$1 WHERE company_id='company'")
                    .bind(zone)
                    .execute(pool.raw())
                    .await
                    .unwrap();
                let mut connection = pool.raw().acquire().await.unwrap();
                let mut transaction = connection.begin().await.unwrap();
                sqlx::raw_sql("SET TRANSACTION ISOLATION LEVEL SERIALIZABLE")
                    .execute(&mut *transaction)
                    .await
                    .unwrap();
                let now = TimestampMillis::new(instant);
                let command_date = PgPosCommandRepository::new(&mut transaction)
                    .business_date(&company, now)
                    .await
                    .unwrap();
                let current_actor = PosReadActor {
                    expires_at: i64::MAX,
                    ..actor("company", Some("branch"))
                };
                let workspace = pos_workspace(
                    &current_actor,
                    &PosWorkspaceQuery::default(),
                    &PosWorkspaceEntitlements::default(),
                    &mut PgPosWorkspaceRead::new(&mut transaction),
                    now,
                )
                .await
                .unwrap();
                assert_eq!(command_date, expected, "command {zone} at {instant}");
                assert_eq!(
                    workspace.business_date, expected,
                    "workspace {zone} at {instant}"
                );
                assert_eq!(workspace.settings.unwrap().timezone, zone);
                transaction.rollback().await.unwrap();
            }
            sqlx::query(
                "UPDATE pos_settings SET timezone='Invalid/Timezone' WHERE company_id='company'",
            )
            .execute(pool.raw())
            .await
            .unwrap();
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut transaction = connection.begin().await.unwrap();
            sqlx::raw_sql("SET TRANSACTION ISOLATION LEVEL SERIALIZABLE")
                .execute(&mut *transaction)
                .await
                .unwrap();
            let error = PgPosCommandRepository::new(&mut transaction)
                .business_date(&company, NOW)
                .await
                .unwrap_err();
            assert_eq!(business(error).code, "POS_TIMEZONE_INVALID");
            let other_company = CompanyId::new("other-company-without-settings").unwrap();
            let date = PgPosCommandRepository::new(&mut transaction)
                .business_date(&other_company, NOW)
                .await
                .unwrap();
            assert_eq!(date, BUSINESS_DATE);
            transaction.rollback().await.unwrap();
        })
    });
}

#[test]
fn backoffice_owned_reads_real_settings_catalogue_tables_and_redacted_jobs_by_company_branch() {
    with_database(|pool| {
        Box::pin(async move {
            setup(&pool).await;
            sqlx::raw_sql("INSERT INTO pos_catalog(product_id,company_id,category,kind,recipe_json,modifiers_json,schedule_json) VALUES ('product','company','Lunch','recipe','[]','[]','{\"demoDefault\":true,\"provenance\":\"Pending restaurant confirmation\"}'),('product-f','foreign','Private','stock','[]','[]','{}'); INSERT INTO pos_register_catalog(register_id,product_id,enabled) VALUES ('register','product',true),('register-b','product',true); INSERT INTO pos_tables(id,register_id,name,seats) VALUES ('table','register','Table 1',4),('table-b','register-b','Table B',2),('table-f','register-f','Private',2); INSERT INTO pos_jobs(id,company_id,kind,record_id,state,last_error,payload_json,created_at) VALUES ('job','company','connect','source','exception','Needs review','{\"secret\":\"must never leave the owner\"}',1),('job-f','foreign','connect','source-f','exception','Foreign','{}',1)").execute(pool.raw()).await.unwrap();
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            sqlx::raw_sql("SET TRANSACTION ISOLATION LEVEL SERIALIZABLE")
                .execute(&mut *tx)
                .await
                .unwrap();
            let mut current = actor("company", Some("branch"));
            current.permissions = vec!["pos.configure".into(), "pos.approve".into()];
            let source = PgPosWorkspaceRead::new(&mut tx)
                .backoffice_owned(&current, PosWorkspaceTab::Settings, &[])
                .await
                .unwrap();
            assert_eq!(source.registers.len(), 1);
            assert_eq!(source.registers[0]["id"], "register");
            assert_eq!(source.catalogue.len(), 1);
            assert_eq!(source.catalogue[0]["category"], "Lunch");
            assert_eq!(source.catalogue[0]["register_ids_json"], "[\"register\"]");
            assert_eq!(source.tables.len(), 1);
            assert_eq!(source.tables[0]["id"], "table");
            assert!(source.jobs.is_empty());
            assert_eq!(source.settings.unwrap()["version"], 3);
            current.branch_id = None;
            let source = PgPosWorkspaceRead::new(&mut tx)
                .backoffice_owned(&current, PosWorkspaceTab::Settings, &[])
                .await
                .unwrap();
            assert_eq!(source.registers.len(), 2);
            assert_eq!(source.jobs.len(), 1);
            assert!(source.jobs[0].get("payload_json").is_none());
            assert_eq!(source.jobs[0]["id"], "job");
            tx.rollback().await.unwrap();
        })
    });
}

#[test]
fn backoffice_reports_allocate_costs_returns_and_exclude_real_room_charge_keys() {
    with_database(|pool| {
        Box::pin(async move {
            setup(&pool).await;
            sqlx::raw_sql("UPDATE pos_fulfillments SET cost_minor=50000 WHERE id='fulfillment'; UPDATE pos_lines SET refunded_minor=1000,refunded_tax_minor=70,returned_cost_minor=2000 WHERE id='line'").execute(pool.raw()).await.unwrap();
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            sqlx::raw_sql("SET TRANSACTION ISOLATION LEVEL SERIALIZABLE")
                .execute(&mut *tx)
                .await
                .unwrap();
            let current = actor("company", Some("branch"));
            let source = PgPosWorkspaceRead::new(&mut tx)
                .backoffice_owned(&current, PosWorkspaceTab::Reports, &[])
                .await
                .unwrap();
            assert_eq!(source.reports.len(), 1);
            let row = &source.reports[0];
            assert_eq!(row["bills"], 1);
            assert_eq!(row["cost_minor"], 48000);
            assert_eq!(row["refunds_minor"], 1000);
            assert_eq!(row["gross_profit_minor"], 51070);
            assert_eq!(source.payment_mix.len(), 1);
            assert_eq!(source.payment_mix[0]["received_minor"], 107000);
            assert_eq!(source.day_closes.len(), 2);
            assert!(source.settlements.is_empty());
            assert!(source.catalogue.is_empty());
            let excluded = PgPosWorkspaceRead::new(&mut tx)
                .backoffice_owned(
                    &current,
                    PosWorkspaceTab::Reports,
                    &["pos:sale-completed:sale-completed".into()],
                )
                .await
                .unwrap();
            assert!(excluded.reports.is_empty());
            tx.rollback().await.unwrap();
        })
    });
}

#[test]
fn split_workspace_read_without_pms_tables_uses_no_legacy_sql() {
    with_database(|pool| {
        Box::pin(async move {
            setup(&pool).await;
            sqlx::raw_sql("INSERT INTO pms_properties(id,company_id,branch_id,name,business_date,state,config_json,version,created_by,updated_at) VALUES('prop-1','company','branch','Split Hotel','2027-01-15','open','{}',1,'cashier',1700000000000); UPDATE pos_registers SET mode='restaurant',property_id='prop-1' WHERE id='register';").execute(pool.raw()).await.unwrap();
            sqlx::raw_sql("DO $drop$ DECLARE names text[]; t text; BEGIN SELECT array_agg(tablename) INTO names FROM pg_tables WHERE schemaname='public' AND tablename LIKE 'pms_%'; FOREACH t IN ARRAY names LOOP EXECUTE format('DROP TABLE IF EXISTS %I CASCADE',t); END LOOP; END $drop$;").execute(pool.raw()).await.unwrap();
            let absent: i64 = sqlx::query_scalar("SELECT count(*) FROM pg_tables WHERE schemaname='public' AND tablename LIKE 'pms_%'").fetch_one(pool.raw()).await.unwrap();
            assert_eq!(absent, 0);
            let properties: Option<String> = sqlx::query_scalar("SELECT to_regclass('pms_properties')::text").fetch_one(pool.raw()).await.unwrap();
            assert_eq!(properties, None);
            let workspace = read(&pool, actor("company", Some("branch")), PosWorkspaceQuery::default()).await.unwrap();
            assert_eq!(workspace.registers.iter().map(|row| row.id.as_str()).collect::<Vec<_>>(), vec!["register"]);
            assert_eq!(workspace.registers[0].warehouse_name, "Warehouse");
            let settings = workspace.settings.as_ref().unwrap();
            assert_eq!(settings.currency, "THB");
            assert_eq!(settings.cashier_discount_bps, 500);
            assert_eq!(settings.version, 3);
            assert_eq!(workspace.shifts.iter().map(|row| row.id.as_str()).collect::<Vec<_>>(), vec!["shift-1", "shift-closed"]);
            assert_eq!(workspace.shifts[0].cash_expected_minor, 237_000);
            assert_eq!(workspace.sales.iter().map(|row| row.id.as_str()).collect::<Vec<_>>(), vec!["sale-open", "sale-completed"]);
            assert_eq!(workspace.day.state, "prepared");
            assert_eq!(workspace.day.close.as_ref().map(|close| close.id.as_str()), Some("day"));
            let foreign = read(&pool, actor("foreign", Some("foreign-branch")), PosWorkspaceQuery::default()).await.unwrap();
            assert_eq!(foreign.registers.iter().map(|row| row.id.as_str()).collect::<Vec<_>>(), vec!["register-f"]);
            assert_eq!(foreign.sales.iter().map(|row| row.id.as_str()).collect::<Vec<_>>(), vec!["sale-f"]);
            assert_eq!(foreign.settings.as_ref().unwrap().currency, "USD");
            let current = actor("company", Some("branch"));
            let query = PosWorkspaceQuery::default();
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            sqlx::raw_sql("SET TRANSACTION ISOLATION LEVEL SERIALIZABLE").execute(&mut *tx).await.unwrap();
            let source = PgPosWorkspaceRead::new(&mut tx).front_owned_with_register_hotels(&current, &query, false, false, NOW, &[]).await.unwrap();
            assert_eq!(source.register_hotels.len(), 1);
            assert_eq!(source.register_hotels[0]["register_id"], "register");
            assert!(source.register_hotels[0]["hotel_name"].is_null());
            assert!(source.register_hotels[0]["hotel_state"].is_null());
            assert!(source.register_hotels[0]["business_date"].is_null());
            assert_eq!(source.register_hotels[0]["finance_approved"], false);
            assert!(source.catalog.is_empty());
            assert_eq!(source.sales.iter().map(|row| row["id"].as_str().unwrap()).collect::<Vec<_>>(), vec!["sale-open"]);
            let matched = PgPosWorkspaceRead::new(&mut tx)
                .front_owned_with_register_hotels(
                    &current,
                    &query,
                    false,
                    false,
                    NOW,
                    &[PosRegisterHotelFact {
                        property_id: "prop-1".into(),
                        company_id: "company".into(),
                        branch_id: Some("branch".into()),
                        hotel_name: Some("Split Hotel".into()),
                        hotel_state: Some("open".into()),
                        business_date: Some("2027-01-15".into()),
                        finance_approved: true,
                    }],
                )
                .await
                .unwrap();
            assert_eq!(matched.register_hotels.len(), 1);
            assert_eq!(matched.register_hotels[0]["register_id"], "register");
            assert_eq!(matched.register_hotels[0]["hotel_name"], "Split Hotel");
            assert_eq!(matched.register_hotels[0]["hotel_state"], "open");
            assert_eq!(matched.register_hotels[0]["business_date"], "2027-01-15");
            assert_eq!(matched.register_hotels[0]["finance_approved"], true);
            assert!(matched.catalog.is_empty());
            assert_eq!(matched.sales.iter().map(|row| row["id"].as_str().unwrap()).collect::<Vec<_>>(), vec!["sale-open"]);
            tx.rollback().await.unwrap();
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            sqlx::raw_sql("SET TRANSACTION ISOLATION LEVEL SERIALIZABLE").execute(&mut *tx).await.unwrap();
            let legacy = PgPosWorkspaceRead::new(&mut tx).front_owned(&current, &query, false, false, NOW).await;
            match legacy {
                Err(PgTransactionError::Persistence(error)) => assert_eq!(error.sql_state(), Some("42P01")),
                Err(other) => panic!("expected the legacy PMS absence failure, got {other:?}"),
                Ok(_) => panic!("legacy front read unexpectedly succeeded without pms_properties"),
            }
            tx.rollback().await.unwrap();
        })
    });
}
