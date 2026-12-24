use erpx_commercial_server::public::purchases::PackageEnforcementMode;
use erpx_platform_runtime_server::public::postgres::{
    DatabaseConfig, DatabasePool, MigrationTrack, PgTransactionError, PgUnitOfWork, PoolLimits,
    TransactionOptions, connect_pool, load_migrations, migrate_database,
};
use erpx_platform_shared_server::public::{
    BusinessError, CompanyId, FailureKind, RecordId, TimestampMillis,
};
use erpx_sales_server::public::customer_followup_work::{
    CustomerFollowupWorkItem, FollowupActor, PgCustomerFollowupWork, customer_followup_work,
};
use erpx_sales_server::public::native_r3_followup_detail::{
    DetailInput, PgFollowupDetailStore, read_detail, read_detail_on_connection, render_detail,
};
use erpx_sales_server::public::sales_documents::{
    PgSalesDocumentRead, SalesDocumentKind, SalesDocumentReadActor, SalesDocumentsPage,
    sales_documents,
};
use erpx_sales_server::public::sales_service_products::{
    PgSalesServiceProductRead, SalesServiceProductReadActor, SalesServiceProductRow,
    sales_service_products,
};
use serde_json::Value;
use sqlx::{AssertSqlSafe, Connection, PgConnection, Row, postgres::PgConnectOptions};
use std::{
    str::FromStr,
    sync::atomic::{AtomicU64, Ordering},
    time::Duration,
};

const NOW: TimestampMillis = TimestampMillis::new(1_800_000_000_000);
const NOW_MS: i64 = 1_800_000_000_000;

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

fn doc_actor(
    company: &str,
    branch: Option<&str>,
    permissions: &[&str],
    modules: &[&str],
    expires_at: i64,
) -> SalesDocumentReadActor {
    SalesDocumentReadActor {
        user_id: "owner".into(),
        company_id: CompanyId::new(company).unwrap(),
        branch_id: branch.map(|value| RecordId::new(value).unwrap()),
        department_id: None,
        permissions: permissions
            .iter()
            .map(|value| (*value).to_owned())
            .collect(),
        modules: modules.iter().map(|value| (*value).to_owned()).collect(),
        expires_at,
    }
}

fn svc_actor(
    company: &str,
    permissions: &[&str],
    modules: &[&str],
    expires_at: i64,
) -> SalesServiceProductReadActor {
    SalesServiceProductReadActor {
        user_id: "owner".into(),
        company_id: CompanyId::new(company).unwrap(),
        branch_id: None,
        department_id: None,
        permissions: permissions
            .iter()
            .map(|value| (*value).to_owned())
            .collect(),
        modules: modules.iter().map(|value| (*value).to_owned()).collect(),
        expires_at,
    }
}

fn followup_actor(company: &str, branch: Option<&str>, permissions: &[&str]) -> FollowupActor {
    FollowupActor {
        user_id: "owner".into(),
        company_id: company.into(),
        branch_id: branch.map(|value| value.to_owned()),
        department_id: None,
        assignment_id: "assignment-owner".into(),
        role: "sales_exit_manager".into(),
        session_id: None,
        assignment_version: None,
        permissions: permissions
            .iter()
            .map(|value| (*value).to_owned())
            .collect(),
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
         ('other-branch','branch','other-branch','Other branch',NULL,'company',NULL,'active',1),\
         ('foreign','company','foreign','Foreign',NULL,'foreign',NULL,'active',1),\
         ('foreign-branch','branch','foreign-branch','Foreign branch',NULL,'foreign',NULL,'active',1);\
         INSERT INTO iam_roles(company_id,id,name,built_in,published_revision,status) VALUES('*','sales_exit_manager','Sales exit manager',false,1,'active');\
         INSERT INTO iam_role_revisions(company_id,role_id,revision,permissions_json,grantable_json,scopes_json,created_by,created_at) VALUES('*','sales_exit_manager',1,'[\"commerce.read\",\"commerce.sales\"]','[]','[\"holding\",\"branch\",\"department\"]','fixture',0);\
         INSERT INTO iam_members(company_id,user_id,principal_id,status,login_policy,version) VALUES\
         ('company','owner','local:owner','active','local',1),\
         ('foreign','owner','local:owner','active','local',1);\
         INSERT INTO assignments(id,user_id,role,modules_json,company_id,branch_id,valid_from,valid_until,revoked_at,scope_kind,scope_node_id,source) VALUES\
         ('assignment-owner','owner','sales_exit_manager','[]','company','branch',0,9000000000000,NULL,'holding',NULL,'manual'),\
         ('assignment-foreign','owner','sales_exit_manager','[]','foreign','foreign-branch',0,9000000000000,NULL,'holding',NULL,'manual');\
         INSERT INTO hr_people(id,company_id,user_id,legal_name,country_code,status,version,created_by,created_at,updated_at,merged_into_id) VALUES\
         ('person-owner','company','owner','Person owner','TH','active',1,'fixture',1,1,NULL);\
         INSERT INTO hr_engagements(id,company_id,person_id,worker_type,employment_type,status,start_date,end_date,job_title,currency,version,created_by,created_at,updated_at) VALUES\
         ('engagement-owner','company','person-owner','employee','salaried','active','2020-01-01',NULL,'Sales','THB',1,'fixture',1,1);\
         INSERT INTO finance_parties(id,company_id,kind,code,name,currency,status,version,created_at,updated_at) VALUES \
         ('customer','company','customer','C1','Acme Customer','THB','active',1,10,10),\
         ('customer-2','company','customer','C2','Strong Customer','THB','active',1,10,10),\
         ('foreign-customer','foreign','customer','C1','Foreign Customer','USD','active',1,10,10);\
         INSERT INTO commerce_warehouses(id,company_id,branch_id,code,name,status,version) VALUES \
         ('warehouse','company','branch','WH','Warehouse','active',1),\
         ('foreign-warehouse','foreign','foreign-branch','WH','Foreign warehouse','active',1);\
         INSERT INTO commerce_orders(id,company_id,branch_id,department_id,kind,number,party_id,warehouse_id,currency,order_date,due_date,note,state,subtotal_minor,tax_minor,source_id,version,created_by,approved_by,created_at,updated_at) VALUES \
         ('quote-1','company','branch',NULL,'quote','QT-1','customer','warehouse','THB','2026-11-04','2026-11-18','','draft',1000,70,NULL,1,'owner',NULL,100,100),\
         ('quote-2','company','branch',NULL,'quote','QT-2','customer-2','warehouse','THB','2026-11-05','2026-11-19','','submitted',2000,140,NULL,2,'owner',NULL,200,200),\
         ('sale-1','company','branch',NULL,'sales','SO-1','customer','warehouse','THB','2026-11-06','2026-11-20','','confirmed',3000,210,NULL,1,'owner',NULL,300,300),\
         ('quote-foreign','foreign','foreign-branch',NULL,'quote','QT-F','foreign-customer','foreign-warehouse','USD','2026-11-10','2026-11-24','','draft',700,0,NULL,1,'owner',NULL,700,700),\
         ('purchase-1','company','branch',NULL,'purchase','PO-1','customer','warehouse','THB','2026-11-11','2026-11-25','','draft',800,56,NULL,1,'owner',NULL,800,800);\
         INSERT INTO commerce_products(id,company_id,sku,name,unit,price_minor,tax_bps,status,version,item_type,tracking_mode) VALUES \
         ('svc-1','company','SKU-SVC-1','Consulting','hour',12500,700,'active',1,'service','none'),\
         ('svc-2','company','SKU-SVC-2','Support','hour',5000,0,'archived',1,'service','none'),\
         ('goods-1','company','SKU-GOODS','Widget','each',1000,700,'active',1,'stock','none'),\
         ('svc-foreign','foreign','SKU-SVC-F','Foreign service','hour',900,0,'active',1,'service','none');\
         INSERT INTO customer_followups(id,company_id,order_id,owner_id,due_date,next_action,status,version,created_by,created_at,updated_at) VALUES \
         ('fu-quote','company','quote-1','owner','2026-10-01','Call customer','open',1,'owner',1,1),\
         ('fu-sale','company','sale-1','owner','2026-10-01','Call customer','open',1,'owner',1,1),\
         ('fu-foreign','foreign','quote-foreign','owner','2026-10-01','Call foreign customer','open',1,'owner',1,1);\
         INSERT INTO customer_followup_events(id,followup_id,version,action,actor_id,owner_id,due_date,reason,created_at) VALUES \
         ('event-1','fu-quote',1,'create','owner','owner','2026-10-01','Call customer',1);",
    )
    .execute(pool.raw())
    .await
    .unwrap();
}

async fn documents_page(
    pool: &DatabasePool,
    actor: SalesDocumentReadActor,
    kind: SalesDocumentKind,
    search: &str,
    status: Option<&str>,
    cursor: Option<&str>,
) -> Result<SalesDocumentsPage, PgTransactionError<BusinessError>> {
    let search = search.to_owned();
    let status = status.map(str::to_owned);
    let cursor = cursor.map(str::to_owned);
    PgUnitOfWork::new(pool.clone())
        .run::<SalesDocumentsPage, BusinessError, _>(
            TransactionOptions::default(),
            move |connection| {
                let current = actor.clone();
                let search = search.clone();
                let status = status.clone();
                let cursor = cursor.clone();
                Box::pin(async move {
                    let mut reader = PgSalesDocumentRead::new(connection);
                    sales_documents(
                        &current,
                        &mut reader,
                        kind,
                        &search,
                        status.as_deref(),
                        cursor.as_deref(),
                        NOW,
                    )
                    .await
                })
            },
        )
        .await
}

async fn service_rows(
    pool: &DatabasePool,
    actor: SalesServiceProductReadActor,
) -> Result<Vec<SalesServiceProductRow>, PgTransactionError<BusinessError>> {
    PgUnitOfWork::new(pool.clone())
        .run::<Vec<SalesServiceProductRow>, BusinessError, _>(
            TransactionOptions::default(),
            move |connection| {
                let current = actor.clone();
                Box::pin(async move {
                    let mut reader = PgSalesServiceProductRead::new(connection);
                    sales_service_products(&current, &mut reader, NOW).await
                })
            },
        )
        .await
}

async fn followup_items(
    pool: &DatabasePool,
    who: FollowupActor,
) -> Result<Vec<CustomerFollowupWorkItem>, PgTransactionError<BusinessError>> {
    PgUnitOfWork::new(pool.clone())
        .run::<Vec<CustomerFollowupWorkItem>, BusinessError, _>(
            TransactionOptions::default(),
            move |connection| {
                let who = who.clone();
                Box::pin(async move {
                    let mut pg =
                        PgCustomerFollowupWork::new(connection, PackageEnforcementMode::Disabled);
                    customer_followup_work(
                        &mut pg,
                        &who,
                        PackageEnforcementMode::Disabled,
                        TimestampMillis::new(NOW_MS),
                    )
                    .await
                    .map_err(PgTransactionError::Business)
                })
            },
        )
        .await
}

async fn detail_value(
    pool: &DatabasePool,
    company: &str,
    branch: Option<&str>,
    followup_id: &str,
) -> Result<Value, PgTransactionError<BusinessError>> {
    let company = company.to_owned();
    let branch = branch.map(str::to_owned);
    let followup_id = followup_id.to_owned();
    PgUnitOfWork::new(pool.clone())
        .run::<Value, BusinessError, _>(TransactionOptions::default(), move |connection| {
            let company = company.clone();
            let branch = branch.clone();
            let followup_id = followup_id.clone();
            Box::pin(async move {
                let input = DetailInput {
                    company_id: &company,
                    branch_id: branch.as_deref(),
                    department_id: None,
                    followup_id: &followup_id,
                    user_id: "owner",
                    can_read: true,
                    can_sell: true,
                    can_manage: true,
                    quote_history: true,
                    sales_history: true,
                };
                let rows = read_detail_on_connection(connection, input).await?;
                render_detail(rows, input).map_err(PgTransactionError::Business)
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
        let name = format!("erpx_dev_rust_salsexit_{token}");
        let lease = format!("erpx-rust-sales-exit-test:{token}");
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
fn documents_read_allowed_denied_missing_and_reread() {
    with_database(|pool| {
        Box::pin(async move {
            setup(&pool).await;
            let granted = doc_actor(
                "company",
                None,
                &["commerce.read"],
                &["sales"],
                NOW.get() + 60_000,
            );
            let quotes = documents_page(&pool, granted.clone(), SalesDocumentKind::Quote, "", None, None)
                .await
                .unwrap();
            let quote_keys: Vec<(&str, &str, &str, i64, i64)> = quotes
                .items
                .iter()
                .map(|row| {
                    (
                        row.id.as_str(),
                        row.number.as_str(),
                        row.party_name.as_str(),
                        row.total_minor,
                        row.version,
                    )
                })
                .collect();
            assert_eq!(
                quote_keys,
                vec![
                    ("quote-2", "QT-2", "Strong Customer", 2140, 2),
                    ("quote-1", "QT-1", "Acme Customer", 1070, 1),
                ]
            );
            assert!(quotes.items.iter().all(|row| row.kind == "quote"));
            assert!(!quotes.has_more);
            assert_eq!(quotes.next_cursor, None);
            let sales = documents_page(&pool, granted.clone(), SalesDocumentKind::Sales, "", None, None)
                .await
                .unwrap();
            assert_eq!(
                sales.items.iter().map(|row| row.id.as_str()).collect::<Vec<_>>(),
                vec!["sale-1"]
            );
            let reread = documents_page(&pool, granted.clone(), SalesDocumentKind::Quote, "", None, None)
                .await
                .unwrap();
            let reread_keys: Vec<(&str, &str, &str, i64, i64)> = reread
                .items
                .iter()
                .map(|row| {
                    (
                        row.id.as_str(),
                        row.number.as_str(),
                        row.party_name.as_str(),
                        row.total_minor,
                        row.version,
                    )
                })
                .collect();
            assert_eq!(reread_keys, quote_keys);
            assert_eq!(reread.has_more, quotes.has_more);
            assert_eq!(reread.next_cursor, quotes.next_cursor);
            let foreign = doc_actor(
                "foreign",
                Some("foreign-branch"),
                &["commerce.read"],
                &["sales"],
                NOW.get() + 60_000,
            );
            let foreign_page =
                documents_page(&pool, foreign, SalesDocumentKind::Quote, "", None, None)
                    .await
                    .unwrap();
            assert_eq!(
                foreign_page
                    .items
                    .iter()
                    .map(|row| row.id.as_str())
                    .collect::<Vec<_>>(),
                vec!["quote-foreign"]
            );
            let no_permission = doc_actor("company", None, &[], &["sales"], NOW.get() + 60_000);
            denied(
                documents_page(&pool, no_permission, SalesDocumentKind::Quote, "", None, None).await,
                FailureKind::Forbidden,
                "SALES_PERMISSION_REQUIRED",
            );
            let wrong_module = doc_actor(
                "company",
                None,
                &["commerce.read"],
                &["finance"],
                NOW.get() + 60_000,
            );
            denied(
                documents_page(&pool, wrong_module, SalesDocumentKind::Quote, "", None, None).await,
                FailureKind::Forbidden,
                "SALES_MODULE_FORBIDDEN",
            );
            let expired = doc_actor(
                "company",
                None,
                &["commerce.read"],
                &["sales"],
                NOW.get(),
            );
            denied(
                documents_page(&pool, expired, SalesDocumentKind::Quote, "", None, None).await,
                FailureKind::Conflict,
                "WORK_CONTEXT_CHANGED",
            );
            let ghost = doc_actor(
                "ghost",
                None,
                &["commerce.read"],
                &["sales"],
                NOW.get() + 60_000,
            );
            let ghost_page = documents_page(&pool, ghost, SalesDocumentKind::Quote, "", None, None)
                .await
                .unwrap();
            assert!(ghost_page.items.is_empty());
            assert!(!ghost_page.has_more);
            assert_eq!(ghost_page.next_cursor, None);
            let unmatched =
                documents_page(&pool, granted.clone(), SalesDocumentKind::Quote, "zzz-no-match", None, None)
                    .await
                    .unwrap();
            assert!(unmatched.items.is_empty());
            denied(
                documents_page(
                    &pool,
                    granted.clone(),
                    SalesDocumentKind::Quote,
                    "",
                    Some("bogus"),
                    None,
                )
                .await,
                FailureKind::InvalidInput,
                "SALES_DOCUMENT_STATUS_INVALID",
            );
            denied(
                documents_page(
                    &pool,
                    granted.clone(),
                    SalesDocumentKind::Quote,
                    "",
                    None,
                    Some("not-a-cursor"),
                )
                .await,
                FailureKind::InvalidInput,
                "SALES_DOCUMENTS_CURSOR_INVALID",
            );
            sqlx::query("UPDATE commerce_orders SET number='QT-1R' WHERE id='quote-1'")
                .execute(pool.raw())
                .await
                .unwrap();
            let renamed =
                documents_page(&pool, granted, SalesDocumentKind::Quote, "QT-1R", None, None)
                    .await
                    .unwrap();
            assert_eq!(
                renamed.items.iter().map(|row| row.id.as_str()).collect::<Vec<_>>(),
                vec!["quote-1"]
            );
            assert_eq!(renamed.items[0].number, "QT-1R");
        })
    });
}

#[test]
fn service_products_read_allowed_denied_missing_and_reread() {
    with_database(|pool| {
        Box::pin(async move {
            setup(&pool).await;
            let granted = svc_actor(
                "company",
                &["commerce.read", "commerce.sales"],
                &["sales"],
                NOW.get() + 60_000,
            );
            let rows = service_rows(&pool, granted.clone()).await.unwrap();
            assert_eq!(
                rows.iter().map(|row| row.id.as_str()).collect::<Vec<_>>(),
                vec!["svc-1", "svc-2"]
            );
            assert_eq!(rows[0].sku, "SKU-SVC-1");
            assert_eq!(rows[0].name, "Consulting");
            assert_eq!(rows[0].unit, "hour");
            assert_eq!(rows[0].price_minor, 12500);
            assert_eq!(rows[0].tax_bps, 700);
            assert_eq!(rows[0].status, "active");
            assert_eq!(rows[0].version, 1);
            assert_eq!(rows[1].status, "archived");
            let reread = service_rows(&pool, granted.clone()).await.unwrap();
            assert_eq!(&reread, &rows);
            let foreign = svc_actor(
                "foreign",
                &["commerce.read", "commerce.sales"],
                &["sales"],
                NOW.get() + 60_000,
            );
            let foreign_rows = service_rows(&pool, foreign).await.unwrap();
            assert_eq!(
                foreign_rows
                    .iter()
                    .map(|row| row.id.as_str())
                    .collect::<Vec<_>>(),
                vec!["svc-foreign"]
            );
            let no_sales = svc_actor(
                "company",
                &["commerce.read"],
                &["sales"],
                NOW.get() + 60_000,
            );
            denied(
                service_rows(&pool, no_sales).await,
                FailureKind::Forbidden,
                "SALES_PERMISSION_REQUIRED",
            );
            let no_permission = svc_actor("company", &[], &["sales"], NOW.get() + 60_000);
            denied(
                service_rows(&pool, no_permission).await,
                FailureKind::Forbidden,
                "SALES_PERMISSION_REQUIRED",
            );
            let wrong_module = svc_actor(
                "company",
                &["commerce.read", "commerce.sales"],
                &["finance"],
                NOW.get() + 60_000,
            );
            denied(
                service_rows(&pool, wrong_module).await,
                FailureKind::Forbidden,
                "SALES_MODULE_FORBIDDEN",
            );
            let expired = svc_actor(
                "company",
                &["commerce.read", "commerce.sales"],
                &["sales"],
                NOW.get(),
            );
            denied(
                service_rows(&pool, expired).await,
                FailureKind::Conflict,
                "WORK_CONTEXT_CHANGED",
            );
            let ghost = svc_actor(
                "ghost",
                &["commerce.read", "commerce.sales"],
                &["sales"],
                NOW.get() + 60_000,
            );
            assert!(service_rows(&pool, ghost).await.unwrap().is_empty());
            sqlx::query("UPDATE commerce_products SET name='Consulting Pro' WHERE id='svc-1'")
                .execute(pool.raw())
                .await
                .unwrap();
            let renamed = service_rows(&pool, granted).await.unwrap();
            assert_eq!(renamed.len(), 2);
            assert_eq!(renamed[0].id, "svc-1");
            assert_eq!(renamed[0].name, "Consulting Pro");
            assert_eq!(renamed[1], rows[1]);
        })
    });
}

#[test]
fn followup_work_read_allowed_denied_missing_and_reread() {
    with_database(|pool| {
        Box::pin(async move {
            setup(&pool).await;
            let owner = followup_actor(
                "company",
                Some("branch"),
                &["commerce.read", "commerce.sales"],
            );
            let items = followup_items(&pool, owner.clone()).await.unwrap();
            assert_eq!(
                items
                    .iter()
                    .map(|item| item.presentation.id.as_str())
                    .collect::<Vec<_>>(),
                vec!["fu-quote", "fu-sale"]
            );
            for item in &items {
                assert_eq!(item.presentation.queue, "todo");
                assert!(item.presentation.can_act);
                assert_eq!(item.presentation.relationships, vec!["assigned"]);
                assert_eq!(item.presentation.responsible_queue, "Person owner");
                assert_eq!(item.presentation.title, "Customer follow-up · Acme Customer");
                assert_eq!(item.presentation.next_action, "Call customer");
            }
            let reread = followup_items(&pool, owner.clone()).await.unwrap();
            assert_eq!(&reread, &items);
            let foreign = followup_actor(
                "foreign",
                Some("foreign-branch"),
                &["commerce.read", "commerce.sales"],
            );
            let foreign_items = followup_items(&pool, foreign).await.unwrap();
            assert_eq!(
                foreign_items
                    .iter()
                    .map(|item| item.presentation.id.as_str())
                    .collect::<Vec<_>>(),
                vec!["fu-foreign"]
            );
            let denied_actor =
                followup_actor("company", Some("branch"), &["commerce.sales"]);
            assert!(
                followup_items(&pool, denied_actor)
                    .await
                    .unwrap()
                    .is_empty()
            );
            let unauthenticated = followup_actor("company", Some("branch"), &[]);
            assert!(
                followup_items(&pool, unauthenticated)
                    .await
                    .unwrap()
                    .is_empty()
            );
            let ghost = followup_actor(
                "ghost",
                Some("branch"),
                &["commerce.read", "commerce.sales"],
            );
            assert!(followup_items(&pool, ghost).await.unwrap().is_empty());
            let other_branch = followup_actor(
                "company",
                Some("other-branch"),
                &["commerce.read", "commerce.sales"],
            );
            assert!(
                followup_items(&pool, other_branch)
                    .await
                    .unwrap()
                    .is_empty()
            );
            sqlx::query("UPDATE customer_followups SET next_action='Call again Friday' WHERE id='fu-quote'")
                .execute(pool.raw())
                .await
                .unwrap();
            let renamed = followup_items(&pool, owner).await.unwrap();
            assert_eq!(renamed.len(), 2);
            assert_eq!(renamed[0].presentation.id, "fu-quote");
            assert_eq!(renamed[0].presentation.next_action, "Call again Friday");
            assert_eq!(renamed[0].presentation.detail, "Call again Friday");
            assert_eq!(renamed[1], items[1]);
        })
    });
}

#[test]
fn followup_detail_read_allowed_denied_missing_and_reread() {
    with_database(|pool| {
        Box::pin(async move {
            setup(&pool).await;
            let denied_input = DetailInput {
                company_id: "company",
                branch_id: Some("branch"),
                department_id: None,
                followup_id: "fu-quote",
                user_id: "owner",
                can_read: false,
                can_sell: true,
                can_manage: true,
                quote_history: true,
                sales_history: true,
            };
            let denied_error =
                read_detail(&PgFollowupDetailStore::new(pool.clone()), denied_input)
                .await
                .unwrap_err();
            assert_eq!(denied_error.kind, FailureKind::Forbidden);
            assert_eq!(denied_error.code, "FOLLOWUP_ACCESS_REQUIRED");
            let first = detail_value(&pool, "company", Some("branch"), "fu-quote")
                .await
                .unwrap();
            assert_eq!(first["row"]["id"], "fu-quote");
            assert_eq!(first["row"]["next_action"], "Call customer");
            assert_eq!(first["row"]["customer_name"], "Acme Customer");
            assert_eq!(first["row"]["owner_name"], "Person owner");
            assert_eq!(first["row"]["owner_eligible"], 1);
            assert_eq!(first["row"]["status"], "open");
            assert_eq!(first["canComplete"], true);
            assert_eq!(first["canManage"], true);
            assert_eq!(first["history"].as_array().unwrap().len(), 1);
            assert_eq!(first["history"][0]["action"], "create");
            assert!(first["recipients"].is_array());
            let reread = detail_value(&pool, "company", Some("branch"), "fu-quote")
                .await
                .unwrap();
            assert_eq!(&reread, &first);
            let foreign_first =
                detail_value(&pool, "foreign", Some("foreign-branch"), "fu-foreign")
                    .await
                    .unwrap();
            assert_eq!(foreign_first["row"]["id"], "fu-foreign");
            denied(
                detail_value(&pool, "company", Some("branch"), "fu-missing").await,
                FailureKind::NotFound,
                "CUSTOMER_FOLLOWUP_NOT_FOUND",
            );
            denied(
                detail_value(&pool, "foreign", Some("foreign-branch"), "fu-quote").await,
                FailureKind::NotFound,
                "CUSTOMER_FOLLOWUP_NOT_FOUND",
            );
            denied(
                detail_value(&pool, "company", Some("branch"), "fu-foreign").await,
                FailureKind::NotFound,
                "CUSTOMER_FOLLOWUP_NOT_FOUND",
            );
            denied(
                detail_value(&pool, "", Some("branch"), "fu-quote").await,
                FailureKind::InvalidInput,
                "CUSTOMER_FOLLOWUP_REQUEST_INVALID",
            );
            let after_denied =
                detail_value(&pool, "company", Some("branch"), "fu-quote")
                    .await
                    .unwrap();
            assert_eq!(&after_denied, &first);
            let foreign_after_denied =
                detail_value(&pool, "foreign", Some("foreign-branch"), "fu-foreign")
                    .await
                    .unwrap();
            assert_eq!(&foreign_after_denied, &foreign_first);
            sqlx::query("UPDATE customer_followups SET next_action='Discuss renewal' WHERE id='fu-quote'")
                .execute(pool.raw())
                .await
                .unwrap();
            let renamed = detail_value(&pool, "company", Some("branch"), "fu-quote")
                .await
                .unwrap();
            assert_eq!(renamed["row"]["next_action"], "Discuss renewal");
            assert_eq!(renamed["canComplete"], true);
            assert_eq!(renamed["history"], first["history"]);
        })
    });
}
