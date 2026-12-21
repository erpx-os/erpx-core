use erpx_platform_runtime_server::public::postgres::{
    DatabaseConfig, DatabasePool, MigrationTrack, PgTransactionError, PgUnitOfWork, PoolLimits,
    TransactionOptions, connect_pool, load_migrations, migrate_database,
};
use erpx_platform_shared_server::public::{
    AssignmentId, BusinessError, CommandKey, CompanyId, HoldingId, RecordId, TimestampMillis,
    UserId,
};
use erpx_pos_server::public::commands::{
    PgPosCommandRepository, PosActor, PosBankTransaction, PosCommand, PosConsumptionPart,
    PosFinancePort, PosFuture, PosHospitalityPort, PosInventoryPort, PosInvoiceAllocationRequest,
    PosInvoiceRequest, PosJournalRequest, PosOperation, PosOrganizationPort,
    PosRefundPaymentRequest, PosReceiptRequest, PosResult, PosReturnPart, PosSaleMoneyRequest,
    PosStockRow, execute_pos_command,
};
use sqlx::{AssertSqlSafe, Connection, PgConnection, Row, postgres::PgConnectOptions};
use std::{
    str::FromStr,
    sync::atomic::{AtomicU64, Ordering},
    time::Duration,
};

const NOW: TimestampMillis = TimestampMillis::new(1_800_000_000_000);

struct Finance;
impl PosFinancePort for Finance {
    fn open_period<'a>(&'a mut self, _: &'a CompanyId, _: &'a str) -> PosFuture<'a, ()> {
        Box::pin(async { Ok(()) })
    }
    fn post_journal<'a>(
        &'a mut self,
        request: &'a PosJournalRequest,
    ) -> PosFuture<'a, Option<String>> {
        let journal = request.source_key.split(':').next().map(|value| {
            if value == "cash" {
                "journal-cash".to_owned()
            } else {
                "journal-shift".to_owned()
            }
        });
        Box::pin(async move { Ok(journal) })
    }
    fn party_exists<'a>(&'a mut self, _: &'a CompanyId, _: &'a str) -> PosFuture<'a, bool> {
        Box::pin(async { Ok(true) })
    }
    fn record_receipt<'a>(&'a mut self, _: &'a PosReceiptRequest) -> PosFuture<'a, ()> {
        Box::pin(async { Ok(()) })
    }
    fn record_invoice<'a>(&'a mut self, _: &'a PosInvoiceRequest) -> PosFuture<'a, ()> {
        Box::pin(async { Ok(()) })
    }
    fn bank_transaction<'a>(
        &'a mut self,
        _: &'a CompanyId,
        _: &'a str,
    ) -> PosFuture<'a, Option<PosBankTransaction>> {
        Box::pin(async { Ok(None) })
    }
    fn attach_bank_payment<'a>(&'a mut self, _: &'a str, _: &'a str) -> PosFuture<'a, ()> {
        Box::pin(async { Ok(()) })
    }
    fn record_refund_payment<'a>(&'a mut self, _: &'a PosRefundPaymentRequest) -> PosFuture<'a, ()> {
        Box::pin(async { Ok(()) })
    }
    fn capture_sale_money<'a>(&'a mut self, _: &'a PosSaleMoneyRequest) -> PosFuture<'a, ()> {
        Box::pin(async { Ok(()) })
    }
    fn allocate_invoice<'a>(&'a mut self, _: &'a PosInvoiceAllocationRequest) -> PosFuture<'a, ()> {
        Box::pin(async { Ok(()) })
    }
}
#[derive(Clone)]
struct Inventory;
impl PosInventoryPort for Inventory {
    fn queue_consumption<'a>(
        &'a mut self,
        parts: &'a [PosConsumptionPart],
    ) -> PosFuture<'a, i64> {
        Box::pin(async move { Ok(parts.iter().map(|part| part.expected_value_minor).sum()) })
    }
    fn require_consumption_date<'a>(
        &'a mut self,
        _company: &'a CompanyId,
        _parts: &'a [PosConsumptionPart],
        _date: &'a str,
    ) -> PosFuture<'a, ()> {
        Box::pin(async { Ok(()) })
    }
    fn queue_return<'a>(&'a mut self, _: &'a [PosReturnPart]) -> PosFuture<'a, ()> {
        Box::pin(async { Ok(()) })
    }
}
struct Hospitality;
impl PosHospitalityPort for Hospitality {
    fn hotel_day_open<'a>(
        &'a mut self,
        _: &'a CompanyId,
        _: &'a str,
        _: &'a str,
        _: &'a str,
    ) -> PosFuture<'a, bool> {
        Box::pin(async { Ok(true) })
    }
    fn room_charge_exists<'a>(&'a mut self, _: &'a str) -> PosFuture<'a, bool> {
        Box::pin(async { Ok(false) })
    }
}
struct Organization;
impl PosOrganizationPort for Organization {
    fn issuer_name<'a>(&'a mut self, _: &'a CompanyId) -> PosFuture<'a, String> {
        Box::pin(async { Ok("Company".into()) })
    }
}

fn actor(user: &str) -> PosActor {
    PosActor {
        user_id: UserId::new(user).unwrap(),
        holding_id: HoldingId::new("h001").unwrap(),
        company_id: CompanyId::new("company").unwrap(),
        branch_id: RecordId::new("branch").ok(),
        department_id: None,
        assignment_id: AssignmentId::new("assignment").unwrap(),
        permissions: vec!["pos.sell".into(), "pos.approve".into(), "finance.approve".into()],
        modules: vec!["pos".into()],
        expires_at: NOW.get() + 60_000,
    }
}
fn command(operation: PosOperation, key: &str, value: serde_json::Value) -> PosCommand {
    PosCommand::parse(operation, CommandKey::new(key).unwrap(), &value).unwrap()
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
         ('branch','branch','branch','Branch',NULL,'company',NULL,'active',1);\
         INSERT INTO commerce_warehouses(id,company_id,branch_id,code,name,status,version) VALUES \
         ('warehouse','company','branch','WH','Warehouse','active',1);\
         INSERT INTO commerce_products(id,company_id,sku,name,price_minor,tax_bps,status,version) VALUES \
         ('product','company','SKU','Product',10000,700,'active',1);\
         INSERT INTO commerce_stock(warehouse_id,product_id,quantity_milli,value_minor) VALUES \
         ('warehouse','product',100000,100000);\
         INSERT INTO finance_charts(id,company_id,name,base_currency,created_by,created_at,updated_at) VALUES \
         ('chart','company','Chart','THB','owner',0,0);\
         INSERT INTO finance_periods(id,company_id,name,start_date,end_date,created_at) VALUES \
         ('period','company','2027','2027-01-01','2027-12-31',0);\
         INSERT INTO finance_journals(id,company_id,chart_id,period_id,journal_number,entry_date,currency,source_type,source_id,memo,status,created_by,created_at,updated_at) VALUES \
         ('journal-shift','company','chart','period','J-SHIFT','2027-01-15','THB','pos','shift','POS-GL-SHIFT','posted','owner',0,0),\
         ('journal-cash','company','chart','period','J-CASH','2027-01-15','THB','pos','cash','POS-GL-CASH','posted','owner',0,0);\
         INSERT INTO pos_settings(company_id,enabled,currency,accounts_json,accounting_prepared_by,accounting_approved_by,version) VALUES \
         ('company',true,'THB','{\"chartId\":\"chart\",\"cash\":\"cash\",\"cashTransfer\":\"transfer\",\"cashDifference\":\"difference\",\"edc\":\"edc\",\"receivable\":\"receivable\",\"advance\":\"advance\",\"bank\":\"bank\",\"revenue\":\"revenue\",\"outputTax\":\"outputTax\",\"cogs\":\"cogs\",\"inventory\":\"inventory\",\"refund\":\"refund\"}','owner','finance',1);\
         INSERT INTO pos_registers(id,company_id,branch_id,warehouse_id,name,mode,active,version) VALUES \
         ('register','company','branch','warehouse','Retail','retail',true,1);\
         INSERT INTO pos_shifts(id,register_id,company_id,branch_id,opened_by,opened_at,opening_minor,state,version,business_date) VALUES \
         ('shift','register','company','branch','cashier',1800000000000,100000,'open',1,'2027-01-15');",
    )
    .execute(pool.raw())
    .await
    .unwrap();
}

async fn run_shift_open(
    pool: &DatabasePool,
    actor: PosActor,
    command: PosCommand,
    sabotage: bool,
) -> Result<PosResult, PgTransactionError<BusinessError>> {
    PgUnitOfWork::new(pool.clone())
        .run::<PosResult, BusinessError, _>(TransactionOptions::default(), move |connection| {
            let actor = actor.clone();
            let command = command.clone();
            Box::pin(async move {
                let mut repository = PgPosCommandRepository::new(connection);
                let mut inventory = Inventory;
                let result = execute_pos_command(
                    &actor,
                    &command,
                    &mut repository,
                    None,
                    None,
                    &mut Finance,
                    &mut inventory,
                    &mut Hospitality,
                    &mut Organization,
                    NOW,
                )
                .await?;
                if sabotage {
                    sqlx::query(
                        "INSERT INTO pos_shifts(id,register_id,company_id,branch_id,opened_by,opened_at,opening_minor,state,version,business_date) \
                         VALUES ($1,'register','company','branch','saboteur',1800000000000,1,'open',1,'2027-01-15')",
                    )
                    .bind(&result.id)
                    .execute(&mut *connection)
                    .await?;
                } else {
                    sqlx::query(
                        "INSERT INTO pos_cash_movements(id,shift_id,amount_minor,reason,created_by,created_at) \
                         VALUES ('rollback-leg-movement',$1,2500,'Rollback proof','cashier',1800000000000)",
                    )
                    .bind(&result.id)
                    .execute(&mut *connection)
                    .await?;
                }
                Ok(result)
            })
        })
        .await
}

async fn run_without_catalog(
    pool: &DatabasePool,
    actor: PosActor,
    command: PosCommand,
    stock: Option<Vec<PosStockRow>>,
) -> Result<PosResult, PgTransactionError<BusinessError>> {
    PgUnitOfWork::new(pool.clone())
        .run::<PosResult, BusinessError, _>(TransactionOptions::default(), move |connection| {
            let actor = actor.clone();
            let command = command.clone();
            let stock = stock.clone();
            Box::pin(async move {
                let mut repository = PgPosCommandRepository::new(connection);
                execute_pos_command(
                    &actor,
                    &command,
                    &mut repository,
                    None,
                    stock.as_deref(),
                    &mut Finance,
                    &mut Inventory,
                    &mut Hospitality,
                    &mut Organization,
                    NOW,
                )
                .await
            })
        })
        .await
}

async fn count(pool: &DatabasePool, sql: &'static str) -> i64 {
    sqlx::query_scalar::<_, i64>(sql)
        .fetch_one(pool.raw())
        .await
        .unwrap()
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
        let name = format!("erpx_dev_rust_posrb_{token}");
        let lease = format!("erpx-rust-pos-rollback-test:{token}");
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
fn failed_transaction_rolls_back_every_write_and_clean_retry_commits() {
    with_database(|pool| {
        Box::pin(async move {
            setup(&pool).await;
            sqlx::raw_sql("DELETE FROM pos_shifts")
                .execute(pool.raw())
                .await
                .unwrap();
            let open_command = || {
                command(
                    PosOperation::ShiftOpen,
                    "tx-rollback-shift-open-0001",
                    serde_json::json!({"registerId":"register","openingMinor":100000}),
                )
            };
            let failed = run_shift_open(&pool, actor("cashier"), open_command(), true).await;
            assert!(
                matches!(failed, Err(PgTransactionError::Persistence(_))),
                "expected persistence failure, got {failed:?}"
            );
            assert_eq!(
                count(&pool, "SELECT count(*) FROM pos_shifts WHERE company_id='company'").await,
                0
            );
            assert_eq!(
                count(&pool, "SELECT count(*) FROM pos_receipts WHERE company_id='company'").await,
                0
            );
            assert_eq!(
                count(&pool, "SELECT count(*) FROM pos_audit WHERE company_id='company'").await,
                0
            );
            let opened = run_shift_open(&pool, actor("cashier"), open_command(), false)
                .await
                .unwrap();
            let shift: (String, String, i64) = sqlx::query_as(
                "SELECT state,business_date,opening_minor FROM pos_shifts WHERE id=$1",
            )
            .bind(&opened.id)
            .fetch_one(pool.raw())
            .await
            .unwrap();
            assert_eq!(shift, ("open".into(), "2027-01-15".into(), 100000));
            assert_eq!(
                count(&pool, "SELECT count(*) FROM pos_receipts WHERE company_id='company'").await,
                1
            );
            assert_eq!(
                count(&pool, "SELECT count(*) FROM pos_audit WHERE company_id='company'").await,
                1
            );
            assert_eq!(
                sqlx::query_scalar::<_, i64>(
                    "SELECT count(*) FROM pos_cash_movements WHERE id='rollback-leg-movement' AND shift_id=$1 AND amount_minor=2500",
                )
                .bind(&opened.id)
                .fetch_one(pool.raw())
                .await
                .unwrap(),
                1
            );
        })
    });
}

#[test]
fn missing_split_product_capability_rolls_back_owner_writes() {
    with_database(|pool| {
        Box::pin(async move {
            setup(&pool).await;
            sqlx::raw_sql(
                "INSERT INTO commerce_products(id,company_id,sku,name,price_minor,tax_bps,status,version) VALUES('product-b','company','SKU-B','Product B',10000,700,'active',1);\
                 INSERT INTO commerce_stock(warehouse_id,product_id,quantity_milli,value_minor) VALUES('warehouse','product-b',100000,100000);\
                 INSERT INTO pos_sales(id,company_id,branch_id,register_id,shift_id,number,currency,business_date,state,subtotal_minor,tax_minor,discount_minor,total_minor,created_by,created_at,updated_at,accounts_json,service_mode,version) VALUES('sale-capability','company','branch','register','shift','POS-CAP','THB','2027-01-15','payment_pending',20000,0,0,20000,'cashier',0,0,(SELECT accounts_json FROM pos_settings WHERE company_id='company'),'retail',1);\
                 INSERT INTO pos_payments(id,sale_id,company_id,method,amount_minor,tendered_minor,state,created_by,created_at,updated_at) VALUES('pay-capability','sale-capability','company','cash',20000,20000,'succeeded','cashier',0,0);\
                 INSERT INTO pos_fulfillments(id,company_id,branch_id,warehouse_id,product_id,quantity_milli,kind,station,recipe_json,accounts_json,currency,business_date,created_at,state,reserved) VALUES\
                 ('capability-fulfilment-a','company','branch','warehouse','product',1000,'stock','Shop','[{\"productId\":\"product\",\"quantityMilli\":1000}]','{}','THB','2027-01-15',0,'draft',false),\
                 ('capability-fulfilment-b','company','branch','warehouse','product-b',1000,'stock','Shop','[{\"productId\":\"product-b\",\"quantityMilli\":1000}]','{}','THB','2027-01-15',0,'draft',false);\
                 INSERT INTO pos_lines(id,sale_id,fulfillment_id,product_id,name,quantity_milli,price_minor,tax_bps,tax_inclusive,discount_minor,subtotal_minor,tax_minor,modifiers_json) VALUES\
                 ('capability-line-a','sale-capability','capability-fulfilment-a','product','Product',1000,10000,0,false,0,10000,0,'[]'),\
                 ('capability-line-b','sale-capability','capability-fulfilment-b','product-b','Product B',1000,10000,0,false,0,10000,0,'[]');",
            )
            .execute(pool.raw())
            .await
            .unwrap();
            let complete = command(
                PosOperation::SaleComplete,
                "capability-rollback-0001",
                serde_json::json!({"id":"sale-capability","expectedVersion":1}),
            );
            let stock = vec![PosStockRow {
                warehouse_id: "warehouse".into(),
                product_id: "product".into(),
                quantity_milli: 100000,
                reserved_milli: 0,
                value_minor: 100000,
            }];
            let failed = run_without_catalog(&pool, actor("manager"), complete, Some(stock)).await;
            assert!(
                matches!(failed, Err(PgTransactionError::Business(ref error)) if error.code == "POS_STOCK_UNAVAILABLE"),
                "expected missing split product capability failure, got {failed:?}"
            );
            let sale: (String, i64, i64) = sqlx::query_as(
                "SELECT state,version,total_minor FROM pos_sales WHERE id='sale-capability'",
            )
            .fetch_one(pool.raw())
            .await
            .unwrap();
            assert_eq!(sale, ("payment_pending".into(), 1, 20000));
            let fulfilments: Vec<(String, i64)> = sqlx::query_as(
                "SELECT state,cost_minor FROM pos_fulfillments WHERE id IN ('capability-fulfilment-a','capability-fulfilment-b') ORDER BY id",
            )
            .fetch_all(pool.raw())
            .await
            .unwrap();
            assert_eq!(fulfilments, vec![("draft".into(), 0), ("draft".into(), 0)]);
            assert_eq!(
                count(&pool, "SELECT count(*) FROM pos_stock_moves WHERE company_id='company'").await,
                0
            );
            assert_eq!(
                count(&pool, "SELECT count(*) FROM pos_reservations WHERE fulfillment_id IN ('capability-fulfilment-a','capability-fulfilment-b')").await,
                0
            );
            assert_eq!(
                count(&pool, "SELECT count(*) FROM pos_postings WHERE company_id='company'").await,
                0
            );
            assert_eq!(
                count(&pool, "SELECT count(*) FROM finance_journals WHERE company_id='company'").await,
                2
            );
            let stock_rows: Vec<(String, i64, i64)> = sqlx::query_as(
                "SELECT product_id,quantity_milli,value_minor FROM commerce_stock WHERE warehouse_id='warehouse' AND product_id IN ('product','product-b') ORDER BY product_id",
            )
            .fetch_all(pool.raw())
            .await
            .unwrap();
            assert_eq!(
                stock_rows,
                vec![("product".into(), 100000, 100000), ("product-b".into(), 100000, 100000)]
            );
            assert_eq!(
                count(&pool, "SELECT count(*) FROM pos_payments WHERE sale_id='sale-capability' AND state='succeeded' AND amount_minor=20000").await,
                1
            );
            assert_eq!(
                count(&pool, "SELECT count(*) FROM pos_receipts WHERE company_id='company'").await,
                0
            );
            assert_eq!(
                count(&pool, "SELECT count(*) FROM pos_audit WHERE company_id='company'").await,
                0
            );
        })
    });
}
