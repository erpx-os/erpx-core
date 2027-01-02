use erpx_field_service_server::public::detail::{
    lock_detail_sources, read_detail_rows, read_service_billing_link, ServiceBillingLinkFacts,
    ServiceDetailRows,
};
use erpx_field_service_server::public::workspace::{
    lock_workspace_sources, read_workspace_rows, FieldWorkspaceRow, FieldWorkspaceRows,
};
use erpx_operations_server::public::field_exceptions::{
    lock_field_exception_sources, read_field_exception, read_field_exception_view,
    read_field_operations_workspace, Exception,
};
use erpx_platform_runtime_server::public::postgres::{
    connect_pool, load_migrations, migrate_database, DatabaseConfig, DatabasePool, MigrationTrack,
    PgTransactionError, PgUnitOfWork, PoolLimits, TransactionOptions,
};
use erpx_platform_shared_server::public::{BusinessError, CompanyId, FailureKind};
use sqlx::{postgres::PgConnectOptions, AssertSqlSafe, Connection, PgConnection, Row};
use std::{
    str::FromStr,
    sync::atomic::{AtomicU64, Ordering},
    time::Duration,
};

fn denied_business<T>(
    result: Result<T, PgTransactionError<BusinessError>>,
    code: &str,
    kind: FailureKind,
) {
    match result {
        Err(PgTransactionError::Business(error)) => {
            assert_eq!(error.code, code);
            assert_eq!(error.kind, kind);
        }
        Err(PgTransactionError::Persistence(_)) => panic!("expected a business failure"),
        Ok(_) => panic!("expected a business failure"),
    }
}

fn denied_persistence<T>(result: Result<T, PgTransactionError<BusinessError>>, code: &str) {
    match result {
        Err(PgTransactionError::Persistence(error)) => assert_eq!(error.code, code),
        Err(PgTransactionError::Business(_)) => panic!("expected a persistence failure"),
        Ok(_) => panic!("expected a persistence failure"),
    }
}

fn company(id: &str) -> CompanyId {
    CompanyId::new(id).unwrap()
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

async fn seed(pool: &DatabasePool) {
    sqlx::raw_sql(
        "INSERT INTO organization_nodes(id,kind,slug,display_name,parent_id,company_id,branch_id,status) VALUES \
         ('company','company','company','Company',NULL,'company',NULL,'active'),\
         ('branch','branch','branch','Branch','company','company','branch','active'),\
         ('branch2','branch','branch2','Branch Two','company','company','branch2','active'),\
         ('foreign','company','foreign','Foreign',NULL,'foreign',NULL,'active'),\
         ('branch-f','branch','branch-f','Foreign Branch','foreign','foreign','branch-f','active');\
         INSERT INTO finance_parties(id,company_id,kind,code,name,currency,created_at,updated_at) VALUES \
         ('customer','company','customer','CUSTOMER','Customer','THB',0,0),\
         ('customer-f','foreign','customer','CUSTOMER-F','Foreign Customer','THB',0,0);\
         INSERT INTO commerce_warehouses(id,company_id,branch_id,code,name) VALUES \
         ('warehouse','company','branch','WAREHOUSE','Warehouse'),\
         ('warehouse-f','foreign','branch-f','WAREHOUSE-F','Foreign Warehouse');\
         INSERT INTO commerce_products(id,company_id,sku,name,price_minor) VALUES \
         ('product','company','PRODUCT','Spare',100),\
         ('product-f','foreign','PRODUCT-F','Foreign Spare',100);\
         INSERT INTO commerce_stock(warehouse_id,product_id,quantity_milli,value_minor) VALUES \
         ('warehouse','product',5000,1000),\
         ('warehouse-f','product-f',5000,1000);\
         INSERT INTO support_tickets(id,company_id,branch_id,order_id,customer_id,title,issue,owner_id,due_date,created_by,created_at,updated_at,source_kind) VALUES \
         ('ticket-a','company','branch',NULL,NULL,'Ticket A','Issue A','tech-a','2026-01-02','fixture-a',0,0,'general'),\
         ('ticket-b','company','branch',NULL,NULL,'Ticket B','Issue B','tech-b','2026-01-02','fixture-a',0,0,'general'),\
         ('ticket-billed','company','branch',NULL,NULL,'Ticket Billed','Billed issue','tech-a','2026-01-02','fixture-a',0,0,'general'),\
         ('ticket-other','company','branch2',NULL,NULL,'Ticket Other','Other branch issue','tech-c','2026-01-02','fixture-a',0,0,'general'),\
         ('ticket-f','foreign','branch-f',NULL,NULL,'Ticket F','Foreign issue','tech-f','2026-01-02','fixture-a',0,0,'general');\
         INSERT INTO field_service_agreements(id,company_id,branch_id,customer_id,title,start_date,end_date,currency,visit_rate_minor,status,created_by,created_at,updated_at) VALUES \
         ('agreement-a','company','branch','customer','Agreement A','2026-01-01','2026-12-31','THB',10000,'draft','fixture-a',10,300),\
         ('agreement-otherbranch','company','branch2','customer','Agreement Other','2026-01-01','2026-12-31','THB',10000,'draft','fixture-a',10,100),\
         ('agreement-f','foreign','branch-f','customer-f','Agreement F','2026-01-01','2026-12-31','THB',10000,'draft','fixture-a',10,50);\
         INSERT INTO field_service_orders(id,company_id,branch_id,department_id,ticket_id,ticket_version,agreement_id,agreement_version,issue,site,technician_id,scheduled_at,status,labor_minutes,completion_evidence,customer_confirmation,version,created_by,created_at,updated_at) VALUES \
         ('order-a','company','branch',NULL,'ticket-a',1,'agreement-a',1,'Issue A','Site A','tech-a',1700000100000,'open',NULL,NULL,NULL,2,'fixture-a',10,300),\
         ('order-b','company','branch','department','ticket-b',1,'agreement-a',1,'Issue B','Site B','tech-b',NULL,'scheduled',NULL,NULL,NULL,1,'fixture-a',10,200),\
         ('order-billed','company','branch',NULL,'ticket-billed',1,'agreement-a',1,'Billed issue','Site C','tech-a',NULL,'billed',60,'evidence','confirmed',3,'fixture-a',10,250),\
         ('order-otherbranch','company','branch2',NULL,'ticket-other',1,'agreement-otherbranch',1,'Other branch issue','Site D','tech-c',NULL,'open',NULL,NULL,NULL,1,'fixture-a',10,100),\
         ('order-f','foreign','branch-f',NULL,'ticket-f',1,'agreement-f',1,'Foreign issue','Site F','tech-f',NULL,'open',NULL,NULL,NULL,1,'fixture-a',10,50);\
         INSERT INTO field_service_order_events(id,order_id,version,action,actor_id,reason,status,technician_id,scheduled_at,details_json,created_at) VALUES \
         ('event-a-dispatch','order-a',2,'dispatch','fixture-a','Dispatch','open','tech-a',1700000100000,'{}',11),\
         ('event-a-reserve','order-a',3,'reserve-part','fixture-a','Reserve spare','open','tech-a',NULL,'{}',12),\
         ('event-a-complete','order-a',5,'complete','tech-a','Visit complete','completed','tech-a',NULL,'{}',13),\
         ('event-b-create','order-b',1,'create','fixture-a','Created','scheduled','tech-b',NULL,'{}',11),\
         ('service-order-event-billing-key','order-billed',3,'release-billing','releaser','Release billing','billed','tech-a',NULL,'{}',12),\
         ('event-billed-complete','order-billed',2,'complete','tech-a','Visit complete','completed','tech-a',NULL,'{}',11),\
         ('event-f-create','order-f',1,'create','fixture-a','Created','open','tech-f',NULL,'{}',11);\
         INSERT INTO field_service_part_reservations(id,order_id,warehouse_id,product_id,quantity_milli,expires_at,created_by,reason,created_at) VALUES \
         ('reservation-a','order-a','warehouse','product',1000,9999999999999,'fixture-a','Reserve spare',10),\
         ('reservation-billed','order-billed','warehouse','product',500,9999999999999,'fixture-a','Reserve spare',20),\
         ('reservation-f','order-f','warehouse-f','product-f',700,9999999999999,'fixture-a','Reserve spare',10);\
         INSERT INTO field_service_billing_releases(id,order_id,agreement_id,customer_id,currency,amount_minor,source_order_version,status,released_by,reason,created_at,pricing_date) VALUES \
         ('field-billing-billing-key','order-billed','agreement-a','customer','THB',10000,3,'released','releaser','Release billing',12,'2026-01-01');\
         INSERT INTO operations_queue_policies(id,company_id,area,name,revision,source_kinds_json,target_minutes,status,created_by,version,created_at,updated_at) VALUES \
         ('policy-a','company','field-service','Field policy',1,'[\"field_service_order\"]',60,'draft','fixture-a',1,10,10),\
         ('policy-f','foreign','field-service','Foreign policy',1,'[\"field_service_order\"]',60,'draft','fixture-a',1,10,10);\
         INSERT INTO operations_exceptions(id,company_id,branch_id,department_id,area,source_kind,source_id,source_version,source_reference_json,policy_id,policy_snapshot_json,title,issue,priority,owner_id,status,due_at,version,created_by,created_at,updated_at) VALUES \
         ('exception-a','company','branch',NULL,'field-service','field_service_order','order-a',2,'{}','policy-a','{}','Exception A','Issue A','high','tech-a','open',1700000200000,3,'fixture-a',10,300),\
         ('exception-b','company','branch',NULL,'field-service','field_service_order','order-b',1,'{}','policy-a','{}','Exception B','Issue B','normal','tech-b','open',1700000200000,1,'fixture-a',10,200),\
         ('exception-otherbranch','company','branch2',NULL,'field-service','field_service_order','order-otherbranch',1,'{}','policy-a','{}','Exception Other','Other branch issue','normal','tech-c','open',1700000200000,1,'fixture-a',10,100),\
         ('exception-nonfield','company','branch',NULL,'field-service','support_ticket','ticket-a',1,'{}','policy-a','{}','Non-field exception','Issue A','normal','tech-a','open',1700000200000,1,'fixture-a',10,400),\
         ('exception-f','foreign','branch-f',NULL,'field-service','field_service_order','order-f',1,'{}','policy-f','{}','Exception F','Foreign issue','normal','tech-f','open',1700000200000,1,'fixture-a',10,50);\
         INSERT INTO operations_exception_events(id,exception_id,version,action,actor_id,reason,status,details_json,created_at) VALUES \
         ('ops-event-a1','exception-a',1,'open','fixture-a','Issue A','open','{}',10),\
         ('ops-event-a2','exception-a',2,'acknowledge','tech-a','Acknowledged','acknowledged','{}',11),\
         ('ops-event-f1','exception-f',1,'open','fixture-a','Foreign issue','open','{}',10);",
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
        let name = format!("erpx_dev_rust_svcexit_{token}");
        let lease = format!("erpx-rust-service-exit-test:{token}");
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

async fn workspace_rows(
    pool: &DatabasePool,
    company_id: &str,
    branch: Option<&str>,
    department: Option<&str>,
) -> Result<FieldWorkspaceRows, PgTransactionError<BusinessError>> {
    let company_id = company(company_id);
    let branch = branch.map(str::to_owned);
    let department = department.map(str::to_owned);
    PgUnitOfWork::new(pool.clone())
        .run(TransactionOptions::default(), move |connection| {
            let company_id = company_id.clone();
            let branch = branch.clone();
            let department = department.clone();
            Box::pin(async move {
                lock_workspace_sources(connection).await?;
                Ok(read_workspace_rows(
                    connection,
                    &company_id,
                    branch.as_deref(),
                    department.as_deref(),
                )
                .await?
                .data()
                .clone())
            })
        })
        .await
}

async fn detail_rows(
    pool: &DatabasePool,
    company_id: &str,
    order_id: &str,
    parts_history: bool,
) -> Result<ServiceDetailRows, PgTransactionError<BusinessError>> {
    let company_id = company(company_id);
    let order_id = order_id.to_owned();
    PgUnitOfWork::new(pool.clone())
        .run(TransactionOptions::default(), move |connection| {
            let company_id = company_id.clone();
            let order_id = order_id.clone();
            Box::pin(async move {
                lock_detail_sources(connection).await?;
                Ok(
                    read_detail_rows(connection, &company_id, &order_id, parts_history)
                        .await?
                        .data()
                        .clone(),
                )
            })
        })
        .await
}

async fn billing_link(
    pool: &DatabasePool,
    company_id: &str,
    order_id: &str,
) -> Result<Option<ServiceBillingLinkFacts>, PgTransactionError<BusinessError>> {
    let company_id = company(company_id);
    let order_id = order_id.to_owned();
    PgUnitOfWork::new(pool.clone())
        .run(TransactionOptions::default(), move |connection| {
            let company_id = company_id.clone();
            let order_id = order_id.clone();
            Box::pin(async move {
                Ok(
                    read_service_billing_link(connection, &company_id, &order_id)
                        .await?
                        .map(|link| link.facts().clone()),
                )
            })
        })
        .await
}

async fn ops_workspace(
    pool: &DatabasePool,
    company_id: &str,
    branch: Option<&str>,
    department: Option<&str>,
) -> Result<serde_json::Value, PgTransactionError<BusinessError>> {
    let company_id = company(company_id);
    let branch = branch.map(str::to_owned);
    let department = department.map(str::to_owned);
    PgUnitOfWork::new(pool.clone())
        .run(TransactionOptions::default(), move |connection| {
            let company_id = company_id.clone();
            let branch = branch.clone();
            let department = department.clone();
            Box::pin(async move {
                lock_field_exception_sources(connection).await?;
                Ok(read_field_operations_workspace(
                    connection,
                    &company_id,
                    branch.as_deref(),
                    department.as_deref(),
                )
                .await?
                .data()
                .clone())
            })
        })
        .await
}

async fn ops_exception(
    pool: &DatabasePool,
    company_id: &str,
    id: &str,
    branch: Option<&str>,
    department: Option<&str>,
) -> Result<Option<Exception>, PgTransactionError<BusinessError>> {
    let company_id = company(company_id);
    let id = id.to_owned();
    let branch = branch.map(str::to_owned);
    let department = department.map(str::to_owned);
    PgUnitOfWork::new(pool.clone())
        .run(TransactionOptions::default(), move |connection| {
            let company_id = company_id.clone();
            let id = id.clone();
            let branch = branch.clone();
            let department = department.clone();
            Box::pin(async move {
                lock_field_exception_sources(connection).await?;
                Ok(read_field_exception(
                    connection,
                    &company_id,
                    &id,
                    branch.as_deref(),
                    department.as_deref(),
                )
                .await?
                .map(|record| record.data().clone()))
            })
        })
        .await
}

async fn ops_view(
    pool: &DatabasePool,
    company_id: &str,
    id: &str,
    branch: Option<&str>,
    department: Option<&str>,
) -> Result<Option<serde_json::Value>, PgTransactionError<BusinessError>> {
    let company_id = company(company_id);
    let id = id.to_owned();
    let branch = branch.map(str::to_owned);
    let department = department.map(str::to_owned);
    PgUnitOfWork::new(pool.clone())
        .run(TransactionOptions::default(), move |connection| {
            let company_id = company_id.clone();
            let id = id.clone();
            let branch = branch.clone();
            let department = department.clone();
            Box::pin(async move {
                lock_field_exception_sources(connection).await?;
                let Some(record) = read_field_exception(
                    connection,
                    &company_id,
                    &id,
                    branch.as_deref(),
                    department.as_deref(),
                )
                .await?
                else {
                    return Ok(None);
                };
                Ok(Some(
                    read_field_exception_view(connection, record)
                        .await?
                        .data()
                        .clone(),
                ))
            })
        })
        .await
}

fn row_ids(rows: &[FieldWorkspaceRow]) -> Vec<&str> {
    rows.iter()
        .map(|row| row.get("id").and_then(|v| v.as_str()).unwrap())
        .collect()
}

fn text<'a>(row: &'a serde_json::Value, key: &str) -> Option<&'a str> {
    row.get(key).and_then(|v| v.as_str())
}

fn number(row: &serde_json::Value, key: &str) -> Option<i64> {
    row.get(key).and_then(|v| v.as_i64())
}

fn field_text<'a>(row: &'a FieldWorkspaceRow, key: &str) -> Option<&'a str> {
    row.get(key).and_then(|v| v.as_str())
}

fn field_number(row: &FieldWorkspaceRow, key: &str) -> Option<i64> {
    row.get(key).and_then(|v| v.as_i64())
}

#[test]
fn jobs_list_read_allowed_denied_missing_and_reread() {
    with_database(|pool| {
        Box::pin(async move {
            migrate(&pool).await;
            seed(&pool).await;
            let all = workspace_rows(&pool, "company", None, None).await.unwrap();
            assert_eq!(
                row_ids(&all.orders),
                vec!["order-a", "order-billed", "order-b", "order-otherbranch"]
            );
            assert_eq!(
                row_ids(&all.agreements),
                vec!["agreement-a", "agreement-otherbranch"]
            );
            let lead = &all.orders[0];
            assert_eq!(field_text(lead, "company_id"), Some("company"));
            assert_eq!(field_text(lead, "branch_id"), Some("branch"));
            assert_eq!(field_text(lead, "issue"), Some("Issue A"));
            assert_eq!(field_text(lead, "site"), Some("Site A"));
            assert_eq!(field_text(lead, "technician_id"), Some("tech-a"));
            assert_eq!(field_text(lead, "status"), Some("open"));
            assert_eq!(field_number(lead, "scheduled_at"), Some(1700000100000));
            assert_eq!(field_number(lead, "version"), Some(2));
            let second_order = all
                .orders
                .iter()
                .find(|row| field_text(row, "id") == Some("order-b"))
                .unwrap();
            assert_eq!(
                second_order.get("scheduled_at"),
                Some(&serde_json::Value::Null)
            );
            assert_eq!(
                field_text(second_order, "department_id"),
                Some("department")
            );
            let linked: Vec<&str> = all
                .linked_agreements
                .iter()
                .map(|row| row.id.as_str())
                .collect();
            assert_eq!(linked, vec!["agreement-a", "agreement-otherbranch"]);
            let completions: Vec<(&str, &str, i64)> = all
                .completions
                .iter()
                .map(|row| (row.order_id.as_str(), row.actor_id.as_str(), row.version))
                .collect();
            assert_eq!(
                completions,
                vec![("order-a", "tech-a", 5), ("order-billed", "tech-a", 2)]
            );
            let reread = workspace_rows(&pool, "company", None, None).await.unwrap();
            assert_eq!(reread.orders, all.orders);
            assert_eq!(reread.agreements, all.agreements);
            let branched = workspace_rows(&pool, "company", Some("branch"), None)
                .await
                .unwrap();
            assert_eq!(
                row_ids(&branched.orders),
                vec!["order-a", "order-billed", "order-b"]
            );
            assert_eq!(row_ids(&branched.agreements), vec!["agreement-a"]);
            let departmented = workspace_rows(&pool, "company", None, Some("department"))
                .await
                .unwrap();
            assert_eq!(row_ids(&departmented.orders), vec!["order-b"]);
            assert!(departmented.agreements.is_empty());
            let foreign = workspace_rows(&pool, "foreign", None, None).await.unwrap();
            assert_eq!(row_ids(&foreign.orders), vec!["order-f"]);
            assert_eq!(row_ids(&foreign.agreements), vec!["agreement-f"]);
            assert_eq!(
                foreign.orders[0].get("company_id").and_then(|v| v.as_str()),
                Some("foreign")
            );
            let ghost = workspace_rows(&pool, "ghost", None, None).await.unwrap();
            assert!(ghost.orders.is_empty());
            assert!(ghost.agreements.is_empty());
            assert!(ghost.linked_agreements.is_empty());
            assert!(ghost.completions.is_empty());
            let mut connection = pool.raw().acquire().await.unwrap();
            denied_persistence(
                read_workspace_rows(&mut connection, &company("company"), None, None).await,
                "FIELD_SERVICE_SERIALIZABLE_REQUIRED",
            );
            denied_persistence(
                lock_workspace_sources(&mut connection).await,
                "FIELD_SERVICE_TRANSACTION_REQUIRED",
            );
            let mut transaction = connection
                .begin_with("BEGIN ISOLATION LEVEL READ COMMITTED")
                .await
                .unwrap();
            denied_persistence(
                read_workspace_rows(&mut transaction, &company("company"), None, None).await,
                "FIELD_SERVICE_SERIALIZABLE_REQUIRED",
            );
            transaction.rollback().await.unwrap();
            drop(connection);
            sqlx::query(
                "UPDATE field_service_orders SET issue='Issue A renamed',updated_at=400 WHERE id='order-a'",
            )
            .execute(pool.raw())
            .await
            .unwrap();
            let after = workspace_rows(&pool, "company", None, None).await.unwrap();
            assert_eq!(
                row_ids(&after.orders),
                vec!["order-a", "order-billed", "order-b", "order-otherbranch"]
            );
            assert_eq!(
                field_text(&after.orders[0], "issue"),
                Some("Issue A renamed")
            );
            assert_eq!(field_number(&after.orders[0], "updated_at"), Some(400));
            assert_eq!(field_number(&after.orders[0], "version"), Some(2));
        })
    });
}

#[test]
fn job_detail_read_allowed_denied_missing_and_reread() {
    with_database(|pool| {
        Box::pin(async move {
            migrate(&pool).await;
            seed(&pool).await;
            let detail = detail_rows(&pool, "company", "order-a", true)
                .await
                .unwrap();
            assert_eq!(detail.parts.len(), 1);
            assert_eq!(text(&detail.parts[0], "id"), Some("reservation-a"));
            assert_eq!(text(&detail.parts[0], "product_id"), Some("product"));
            assert_eq!(text(&detail.parts[0], "warehouse_id"), Some("warehouse"));
            assert_eq!(number(&detail.parts[0], "quantity_milli"), Some(1000));
            let history_versions: Vec<Option<i64>> = detail
                .history
                .iter()
                .map(|row| number(row, "version"))
                .collect();
            assert_eq!(history_versions, vec![Some(2), Some(3), Some(5)]);
            assert_eq!(text(&detail.history[0], "action"), Some("dispatch"));
            assert_eq!(
                detail.history[0]
                    .get("details_json")
                    .and_then(|v| v.as_str()),
                Some("{}")
            );
            assert_eq!(detail.billing, None);
            let reread = detail_rows(&pool, "company", "order-a", true)
                .await
                .unwrap();
            assert_eq!(reread.parts, detail.parts);
            assert_eq!(reread.history, detail.history);
            assert_eq!(reread.billing, detail.billing);
            let gated = detail_rows(&pool, "company", "order-a", false)
                .await
                .unwrap();
            assert!(gated.parts.is_empty());
            let gated_versions: Vec<Option<i64>> = gated
                .history
                .iter()
                .map(|row| number(row, "version"))
                .collect();
            assert_eq!(gated_versions, vec![Some(2), Some(5)]);
            let billed = detail_rows(&pool, "company", "order-billed", true)
                .await
                .unwrap();
            let billing = billed
                .billing
                .as_ref()
                .expect("billed order must carry billing");
            assert_eq!(text(billing, "id"), Some("field-billing-billing-key"));
            assert_eq!(text(billing, "customer_id"), Some("customer"));
            assert_eq!(text(billing, "currency"), Some("THB"));
            assert_eq!(number(billing, "amount_minor"), Some(10000));
            assert_eq!(text(billing, "pricing_date"), Some("2026-01-01"));
            let link = billing_link(&pool, "company", "order-billed")
                .await
                .unwrap()
                .expect("billed order must carry a billing link");
            assert_eq!(link.key, "billing-key");
            assert_eq!(link.order, "order-billed");
            assert_eq!(link.actor, "releaser");
            assert_eq!(link.customer, "customer");
            assert_eq!(link.currency, "THB");
            assert_eq!(link.amount, 10000);
            assert_eq!(link.pricing_date, "2026-01-01");
            assert!(billing_link(&pool, "company", "order-a")
                .await
                .unwrap()
                .is_none());
            assert!(billing_link(&pool, "foreign", "order-billed")
                .await
                .unwrap()
                .is_none());
            denied_business(
                detail_rows(&pool, "company", "order-missing", true).await,
                "FIELD_SERVICE_DETAIL_LIMIT",
                FailureKind::Unavailable,
            );
            denied_business(
                detail_rows(&pool, "company", "order-f", true).await,
                "FIELD_SERVICE_DETAIL_LIMIT",
                FailureKind::Unavailable,
            );
            denied_business(
                detail_rows(&pool, "foreign", "order-a", true).await,
                "FIELD_SERVICE_DETAIL_LIMIT",
                FailureKind::Unavailable,
            );
            let immutable = sqlx::query(
                "UPDATE field_service_order_events SET reason='Changed' WHERE id='event-a-dispatch'",
            )
            .execute(pool.raw())
            .await;
            let error = immutable.unwrap_err();
            assert_eq!(
                error.as_database_error().and_then(|e| e.code()).as_deref(),
                Some("23514")
            );
            assert!(format!("{error:?}").contains("FIELD_SERVICE_HISTORY_IMMUTABLE"));
            let mut connection = pool.raw().acquire().await.unwrap();
            denied_persistence(
                read_detail_rows(&mut connection, &company("company"), "order-a", true).await,
                "FIELD_SERVICE_SERIALIZABLE_REQUIRED",
            );
            denied_persistence(
                lock_detail_sources(&mut connection).await,
                "FIELD_SERVICE_TRANSACTION_REQUIRED",
            );
            let mut transaction = connection
                .begin_with("BEGIN ISOLATION LEVEL READ COMMITTED")
                .await
                .unwrap();
            denied_persistence(
                read_detail_rows(&mut transaction, &company("company"), "order-a", true).await,
                "FIELD_SERVICE_SERIALIZABLE_REQUIRED",
            );
            transaction.rollback().await.unwrap();
            drop(connection);
            sqlx::query(
                "UPDATE field_service_part_reservations SET quantity_milli=1500 WHERE id='reservation-a'",
            )
            .execute(pool.raw())
            .await
            .unwrap();
            let after = detail_rows(&pool, "company", "order-a", true)
                .await
                .unwrap();
            assert_eq!(number(&after.parts[0], "quantity_milli"), Some(1500));
            assert_eq!(after.history, detail.history);
        })
    });
}

fn exception_ids(rows: &[serde_json::Value]) -> Vec<&str> {
    rows.iter().map(|row| text(row, "id").unwrap()).collect()
}

#[test]
fn exceptions_list_read_allowed_denied_missing_and_reread() {
    with_database(|pool| {
        Box::pin(async move {
            migrate(&pool).await;
            seed(&pool).await;
            let all = ops_workspace(&pool, "company", None, None).await.unwrap();
            let exceptions = all["exceptions"].as_array().unwrap();
            assert_eq!(
                exception_ids(exceptions),
                vec!["exception-a", "exception-b", "exception-otherbranch"]
            );
            let lead = &exceptions[0];
            assert_eq!(text(lead, "company_id"), Some("company"));
            assert_eq!(text(lead, "branch_id"), Some("branch"));
            assert_eq!(text(lead, "area"), Some("field-service"));
            assert_eq!(text(lead, "source_kind"), Some("field_service_order"));
            assert_eq!(text(lead, "source_id"), Some("order-a"));
            assert_eq!(number(lead, "source_version"), Some(2));
            assert_eq!(text(lead, "title"), Some("Exception A"));
            assert_eq!(text(lead, "issue"), Some("Issue A"));
            assert_eq!(text(lead, "priority"), Some("high"));
            assert_eq!(text(lead, "status"), Some("open"));
            assert_eq!(text(lead, "owner_id"), Some("tech-a"));
            assert_eq!(number(lead, "version"), Some(3));
            let policies = all["policies"].as_array().unwrap();
            assert_eq!(exception_ids(policies), vec!["policy-a"]);
            let reread = ops_workspace(&pool, "company", None, None).await.unwrap();
            assert_eq!(reread, all);
            let branched = ops_workspace(&pool, "company", Some("branch"), None)
                .await
                .unwrap();
            assert_eq!(
                exception_ids(branched["exceptions"].as_array().unwrap()),
                vec!["exception-a", "exception-b"]
            );
            let foreign = ops_workspace(&pool, "foreign", None, None).await.unwrap();
            assert_eq!(
                exception_ids(foreign["exceptions"].as_array().unwrap()),
                vec!["exception-f"]
            );
            assert_eq!(
                exception_ids(foreign["policies"].as_array().unwrap()),
                vec!["policy-f"]
            );
            let ghost = ops_workspace(&pool, "ghost", None, None).await.unwrap();
            assert!(ghost["exceptions"].as_array().unwrap().is_empty());
            assert!(ghost["policies"].as_array().unwrap().is_empty());
            let mut connection = pool.raw().acquire().await.unwrap();
            denied_persistence(
                read_field_operations_workspace(&mut connection, &company("company"), None, None)
                    .await,
                "OPERATIONS_TRANSACTION_REQUIRED",
            );
            denied_persistence(
                lock_field_exception_sources(&mut connection).await,
                "OPERATIONS_TRANSACTION_REQUIRED",
            );
            let mut transaction = connection
                .begin_with("BEGIN ISOLATION LEVEL READ COMMITTED")
                .await
                .unwrap();
            denied_persistence(
                read_field_operations_workspace(&mut transaction, &company("company"), None, None)
                    .await,
                "OPERATIONS_SERIALIZABLE_REQUIRED",
            );
            transaction.rollback().await.unwrap();
            drop(connection);
            sqlx::query(
                "UPDATE operations_exceptions SET title='Exception A renamed',updated_at=400 WHERE id='exception-a'",
            )
            .execute(pool.raw())
            .await
            .unwrap();
            let after = ops_workspace(&pool, "company", None, None).await.unwrap();
            let after_rows = after["exceptions"].as_array().unwrap();
            assert_eq!(
                exception_ids(after_rows),
                vec!["exception-a", "exception-b", "exception-otherbranch"]
            );
            assert_eq!(text(&after_rows[0], "title"), Some("Exception A renamed"));
            assert_eq!(text(&after_rows[0], "priority"), Some("high"));
            assert_eq!(number(&after_rows[0], "version"), Some(3));
        })
    });
}

#[test]
fn exception_detail_read_allowed_denied_missing_and_reread() {
    with_database(|pool| {
        Box::pin(async move {
            migrate(&pool).await;
            seed(&pool).await;
            let record = ops_exception(&pool, "company", "exception-a", None, None)
                .await
                .unwrap()
                .expect("seeded exception must be readable");
            assert_eq!(record.id, "exception-a");
            assert_eq!(record.company_id, "company");
            assert_eq!(record.branch_id.as_deref(), Some("branch"));
            assert_eq!(record.title, "Exception A");
            assert_eq!(record.issue, "Issue A");
            assert_eq!(record.status, "open");
            assert_eq!(record.priority, "high");
            assert_eq!(record.area, "field-service");
            assert_eq!(record.source_id, "order-a");
            assert_eq!(record.source_version, 2);
            assert_eq!(record.version, 3);
            assert_eq!(record.owner_id, "tech-a");
            let view = ops_view(&pool, "company", "exception-a", None, None)
                .await
                .unwrap()
                .expect("seeded exception view must be readable");
            assert_eq!(text(&view["row"], "id"), Some("exception-a"));
            assert_eq!(text(&view["row"], "title"), Some("Exception A"));
            let history = view["history"].as_array().unwrap();
            assert_eq!(history.len(), 2);
            assert_eq!(text(&history[0], "action"), Some("open"));
            assert_eq!(text(&history[1], "action"), Some("acknowledge"));
            assert_eq!(number(&history[1], "version"), Some(2));
            let reread = ops_view(&pool, "company", "exception-a", None, None)
                .await
                .unwrap();
            assert_eq!(reread.as_ref(), Some(&view));
            let foreign_own = ops_exception(&pool, "foreign", "exception-f", None, None)
                .await
                .unwrap()
                .expect("foreign exception must be readable under its company");
            assert_eq!(foreign_own.company_id, "foreign");
            assert_eq!(foreign_own.source_id, "order-f");
            assert!(ops_exception(&pool, "company", "exception-f", None, None)
                .await
                .unwrap()
                .is_none());
            assert!(ops_exception(&pool, "foreign", "exception-a", None, None)
                .await
                .unwrap()
                .is_none());
            assert!(
                ops_exception(&pool, "company", "exception-missing", None, None)
                    .await
                    .unwrap()
                    .is_none()
            );
            assert!(ops_exception(&pool, "ghost", "exception-a", None, None)
                .await
                .unwrap()
                .is_none());
            assert!(
                ops_exception(&pool, "company", "exception-a", Some("branch2"), None)
                    .await
                    .unwrap()
                    .is_none()
            );
            assert!(
                ops_exception(&pool, "company", "exception-nonfield", None, None)
                    .await
                    .unwrap()
                    .is_none()
            );
            assert_eq!(
                ops_view(&pool, "company", "exception-missing", None, None)
                    .await
                    .unwrap(),
                None
            );
            let mut connection = pool.raw().acquire().await.unwrap();
            denied_persistence(
                read_field_exception(
                    &mut connection,
                    &company("company"),
                    "exception-a",
                    None,
                    None,
                )
                .await,
                "OPERATIONS_TRANSACTION_REQUIRED",
            );
            let mut transaction = connection
                .begin_with("BEGIN ISOLATION LEVEL READ COMMITTED")
                .await
                .unwrap();
            denied_persistence(
                read_field_exception(
                    &mut transaction,
                    &company("company"),
                    "exception-a",
                    None,
                    None,
                )
                .await,
                "OPERATIONS_SERIALIZABLE_REQUIRED",
            );
            transaction.rollback().await.unwrap();
            drop(connection);
            sqlx::query(
                "UPDATE operations_exceptions SET priority='critical' WHERE id='exception-a'",
            )
            .execute(pool.raw())
            .await
            .unwrap();
            let after = ops_view(&pool, "company", "exception-a", None, None)
                .await
                .unwrap()
                .expect("exception must stay readable after the update");
            assert_eq!(text(&after["row"], "priority"), Some("critical"));
            assert_eq!(text(&after["row"], "title"), Some("Exception A"));
            assert_eq!(after["history"].as_array().unwrap().len(), 2);
        })
    });
}
