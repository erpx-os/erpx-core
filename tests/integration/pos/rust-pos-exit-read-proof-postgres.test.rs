use erpx_platform_runtime_server::public::postgres::{
    DatabaseConfig, DatabasePool, MigrationTrack, PgTransactionError, PgUnitOfWork, PoolLimits,
    TransactionOptions, connect_pool, load_migrations, migrate_database,
};
use erpx_platform_shared_server::public::{
    BusinessError, CompanyId, FailureKind, RecordId, TimestampMillis,
};
use erpx_pos_server::public::read::{
    PgPosWorkspaceRead, PosReadActor, PosWorkspace, PosWorkspaceEntitlements, PosWorkspaceQuery,
    PosWorkspaceTab, pos_workspace,
};
use sqlx::{AssertSqlSafe, Connection, PgConnection, Row, postgres::PgConnectOptions};
use std::{
    str::FromStr,
    sync::atomic::{AtomicU64, Ordering},
    time::Duration,
};

const NOW: TimestampMillis = TimestampMillis::new(1_800_000_000_000);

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

fn finance_actor(company: &str, branch: Option<&str>) -> PosReadActor {
    PosReadActor {
        user_id: "accountant".into(),
        company_id: CompanyId::new(company).unwrap(),
        branch_id: branch.map(|value| RecordId::new(value).unwrap()),
        department_id: None,
        permissions: vec!["finance.read".into()],
        modules: vec!["pos".into()],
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

async fn setup(pool: &DatabasePool) {
    migrate(pool).await;
    sqlx::raw_sql(
        "INSERT INTO organization_nodes(id,kind,slug,display_name,parent_id,company_id,branch_id,status,hierarchy_revision) VALUES \
         ('company','company','company','Company',NULL,'company',NULL,'active',1),\
         ('branch','branch','branch','Branch',NULL,'company',NULL,'active',1),\
         ('foreign','company','foreign','Foreign',NULL,'foreign',NULL,'active',1),\
         ('foreign-branch','branch','foreign-branch','Foreign branch',NULL,'foreign',NULL,'active',1);\
         INSERT INTO commerce_warehouses(id,company_id,branch_id,code,name,status,version) VALUES \
         ('warehouse','company','branch','WH','Warehouse','active',1),\
         ('warehouse-f','foreign','foreign-branch','WHF','Foreign warehouse','active',1);\
         INSERT INTO commerce_products(id,company_id,sku,name,unit,price_minor,tax_bps,status,version) VALUES \
         ('product','company','P1','Coffee','each',50000,700,'active',1),\
         ('product-f','foreign','P1','Foreign coffee','each',50000,700,'active',1);\
         INSERT INTO pos_settings(company_id,enabled,currency,timezone,cashier_discount_bps,accounts_json,version) VALUES \
         ('company',true,'THB','Asia/Bangkok',500,'{}',3),\
         ('foreign',true,'USD','Asia/Bangkok',0,'{}',1);\
         INSERT INTO pos_registers(id,company_id,branch_id,warehouse_id,name,mode,active,version) VALUES \
         ('register','company','branch','warehouse','Retail','retail',true,1),\
         ('register-f','foreign','foreign-branch','warehouse-f','Foreign','retail',true,1);\
         INSERT INTO pos_shifts(id,register_id,company_id,branch_id,opened_by,opened_at,opening_minor,state,version,business_date) VALUES \
         ('shift-1','register','company','branch','cashier',1700000000000,100000,'open',2,'2027-01-15'),\
         ('shift-f','register-f','foreign','foreign-branch','cashier',1700000000000,300000,'open',1,'2027-01-15');\
         INSERT INTO pos_cash_movements(id,shift_id,amount_minor,reason,created_by,approved_by,created_at) VALUES \
         ('movement-approved','shift-1',30000,'Approved payout','cashier','reviewer',1700000200000),\
         ('movement-f','shift-f',90000,'Foreign top-up','cashier',NULL,1700000400000);\
         INSERT INTO pos_fulfillments(id,company_id,branch_id,warehouse_id,product_id,quantity_milli,kind,station,recipe_json,accounts_json,currency,business_date,state,created_at) VALUES \
         ('fulfillment','company','branch','warehouse','product',2000,'stock','Kitchen','[]','{}','THB','2027-01-15','delivered',1700000500000),\
         ('fulfillment-f','foreign','foreign-branch','warehouse-f','product-f',2000,'stock','Kitchen','[]','{}','USD','2027-01-15','delivered',1700000500000);\
         INSERT INTO pos_sales(id,company_id,branch_id,register_id,shift_id,number,currency,business_date,state,subtotal_minor,tax_minor,discount_minor,total_minor,created_by,created_at,updated_at,accounts_json,issuer_json,version) VALUES \
         ('sale-completed','company','branch','register','shift-1','POS-0001','THB','2027-01-15','completed',100000,7000,0,107000,'cashier',1700000600000,1700000600000,'{}','{}',4),\
         ('sale-f','foreign','foreign-branch','register-f','shift-f','POS-0004','USD','2027-01-15','completed',40000,0,0,40000,'cashier',1700000900000,1700000900000,'{}','{}',1);\
         INSERT INTO pos_lines(id,sale_id,fulfillment_id,product_id,name,quantity_milli,price_minor,tax_bps,tax_inclusive,discount_minor,subtotal_minor,tax_minor,modifiers_json,returned_milli,refunded_minor) VALUES \
         ('line','sale-completed','fulfillment','product','Coffee',2000,50000,700,false,0,100000,7000,'[]',0,0),\
         ('line-f','sale-f','fulfillment-f','product-f','Foreign coffee',2000,50000,0,false,0,40000,0,'[]',0,0);\
         INSERT INTO pos_payments(id,sale_id,company_id,method,amount_minor,tendered_minor,reference,state,created_by,created_at,updated_at,version,provider_received_at) VALUES \
         ('payment-cash','sale-completed','company','cash',107000,120000,'','succeeded','cashier',1700001000000,1700001000000,1,NULL),\
         ('payment-f','sale-f','foreign','cash',40000,40000,'','succeeded','cashier',1700001000000,1700001000000,1,NULL);\
         INSERT INTO pos_day_closes(id,company_id,branch_id,business_date,currency,state,snapshot_json,source_digest,prepared_by,prepared_at,version,confirmed_by,confirmed_at) VALUES \
         ('day','company','branch','2027-01-15','THB','prepared','{}','digest','cashier',1700001300000,1,NULL,NULL),\
         ('day-f','foreign','foreign-branch','2027-01-15','USD','prepared','{}','digest-f','cashier',1700001300000,1,NULL,NULL);",
    )
    .execute(pool.raw())
    .await
    .unwrap();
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
        assert!(matches!(admin_options.get_port(), 5432 | 49152));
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
        let name = format!("erpx_dev_rust_posexit_{token}");
        let lease = format!("erpx-rust-pos-exit-test:{token}");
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
fn standard_workspace_read_allowed_denied_missing_and_reread() {
    with_database(|pool| {
        Box::pin(async move {
            setup(&pool).await;
            let first = read(
                &pool,
                actor("company", Some("branch")),
                PosWorkspaceQuery::default(),
            )
            .await
            .unwrap();
            assert_eq!(
                first
                    .registers
                    .iter()
                    .map(|row| row.id.as_str())
                    .collect::<Vec<_>>(),
                vec!["register"]
            );
            assert_eq!(first.settings.as_ref().unwrap().currency, "THB");
            assert_eq!(first.settings.as_ref().unwrap().cashier_discount_bps, 500);
            assert_eq!(
                first
                    .sales
                    .iter()
                    .map(|row| row.id.as_str())
                    .collect::<Vec<_>>(),
                vec!["sale-completed"]
            );
            assert_eq!(first.sales[0].total_minor, 107_000);
            assert_eq!(
                first
                    .shifts
                    .iter()
                    .map(|row| row.id.as_str())
                    .collect::<Vec<_>>(),
                vec!["shift-1"]
            );
            let second = read(
                &pool,
                actor("company", Some("branch")),
                PosWorkspaceQuery::default(),
            )
            .await
            .unwrap();
            assert_eq!(first, second);
            sqlx::query(
                "UPDATE pos_settings SET cashier_discount_bps=750, version=version+1 WHERE company_id='company'",
            )
            .execute(pool.raw())
            .await
            .unwrap();
            let third = read(
                &pool,
                actor("company", Some("branch")),
                PosWorkspaceQuery::default(),
            )
            .await
            .unwrap();
            assert_eq!(third.settings.as_ref().unwrap().cashier_discount_bps, 750);
            assert_eq!(third.settings.as_ref().unwrap().version, 4);
            assert_eq!(
                third
                    .sales
                    .iter()
                    .map(|row| row.id.as_str())
                    .collect::<Vec<_>>(),
                vec!["sale-completed"]
            );
            for sale in ["sale-f", "missing-sale"] {
                let error = business(
                    read(
                        &pool,
                        actor("company", Some("branch")),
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
            let mut denied = actor("company", Some("branch"));
            denied.permissions.clear();
            let error = business(
                read(&pool, denied, PosWorkspaceQuery::default())
                    .await
                    .unwrap_err(),
            );
            assert_eq!(error.kind, FailureKind::Forbidden);
            assert_eq!(error.code, "PERMISSION_REQUIRED");
            let mut expired = actor("company", Some("branch"));
            expired.expires_at = NOW.get();
            let error = business(
                read(&pool, expired, PosWorkspaceQuery::default())
                    .await
                    .unwrap_err(),
            );
            assert_eq!(error.kind, FailureKind::Conflict);
            assert_eq!(error.code, "WORK_CONTEXT_CHANGED");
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
            assert_eq!(detail.sale.as_ref().unwrap().number, "POS-0001");
            assert_eq!(detail.lines.len(), 1);
            assert_eq!(detail.payments.len(), 1);
            assert_eq!(detail.payments[0].method, "cash");
        })
    });
}

#[test]
fn finance_workspace_read_allowed_denied_missing_and_reread() {
    with_database(|pool| {
        Box::pin(async move {
            setup(&pool).await;
            let query = PosWorkspaceQuery {
                tab: Some(PosWorkspaceTab::Settings),
                finance_mode: true,
                ..PosWorkspaceQuery::default()
            };
            let first = read(
                &pool,
                finance_actor("company", Some("branch")),
                query.clone(),
            )
            .await
            .unwrap();
            assert_eq!(first.settings.as_ref().unwrap().currency, "THB");
            assert_eq!(
                first
                    .registers
                    .iter()
                    .map(|row| row.id.as_str())
                    .collect::<Vec<_>>(),
                vec!["register"]
            );
            let second = read(
                &pool,
                finance_actor("company", Some("branch")),
                query.clone(),
            )
            .await
            .unwrap();
            assert_eq!(first, second);
            let error = business(
                read(&pool, actor("company", Some("branch")), query.clone())
                    .await
                    .unwrap_err(),
            );
            assert_eq!(error.kind, FailureKind::Forbidden);
            assert_eq!(error.code, "PERMISSION_REQUIRED");
            let error = business(
                read(
                    &pool,
                    finance_actor("company", Some("branch")),
                    PosWorkspaceQuery {
                        finance_mode: true,
                        ..PosWorkspaceQuery::default()
                    },
                )
                .await
                .unwrap_err(),
            );
            assert_eq!(error.kind, FailureKind::Forbidden);
            assert_eq!(error.code, "FINANCE_SOURCE_SELECTION_REQUIRED");
            let ghost = read(
                &pool,
                finance_actor("ghost", Some("ghost-branch")),
                query,
            )
            .await
            .unwrap();
            assert!(ghost.settings.is_none());
            assert!(ghost.registers.is_empty());
            assert!(ghost.sales.is_empty());
        })
    });
}
