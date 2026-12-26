use erpx_customer_360_server::public::customer_portal::{
    CustomerPortalProjection, CustomerPortalRepository, CustomerPortalSharedFiles,
    CustomerSharedFile, PgCustomerPortal, PortalAction, PortalActionRow, PortalBinding,
    PortalCommandFacts, PortalCustomerActor, PortalFuture, PortalPurchaseScope,
};
use erpx_customer_360_server::public::customer_timeline::{
    CustomerTimelineActor, CustomerTimelineFuture, CustomerTimelinePage, CustomerTimelineQuery,
    CustomerTimelineSupportEntitlement, FinalRootEventSources, PgCustomerTimelineRead,
    customer_timeline,
};
use erpx_customer_360_server::public::directory::{
    CustomerDirectoryPage, CustomerDirectoryQuery, PgCustomerDirectoryRead, customer_directory_page,
};
use erpx_field_service_server::public::final_root_consumer::final_root_event_sql;
use erpx_field_service_server::public::final_root_projection::{
    inspect_final_root_projection_sources, lock_final_root_projection_sources,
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
    collections::BTreeMap,
    str::FromStr,
    sync::atomic::{AtomicU64, Ordering},
    time::Duration,
};

const NOW: TimestampMillis = TimestampMillis::new(1_800_000_000_000);
const PORTAL_NOW: i64 = 500;

fn denied<T>(result: Result<T, PgTransactionError<BusinessError>>, code: &str, kind: FailureKind) {
    match result {
        Err(PgTransactionError::Business(error)) => {
            assert_eq!(error.code, code);
            assert_eq!(error.kind, kind);
        }
        Err(PgTransactionError::Persistence(error)) => {
            panic!("expected business {code}, got {error:?}")
        }
        Ok(_) => panic!("expected business {code}"),
    }
}

#[allow(clippy::too_many_arguments)]
fn actor(
    user: &str,
    company: &str,
    branch: Option<&str>,
    department: Option<&str>,
    role: &str,
    assignment: &str,
    permissions: &[&str],
    modules: &[&str],
) -> CustomerTimelineActor {
    CustomerTimelineActor {
        user_id: user.into(),
        company_id: CompanyId::new(company).unwrap(),
        branch_id: branch.map(|v| RecordId::new(v).unwrap()),
        department_id: department.map(|v| RecordId::new(v).unwrap()),
        role: role.into(),
        permissions: permissions.iter().map(|v| (*v).to_owned()).collect(),
        modules: modules.iter().map(|v| (*v).to_owned()).collect(),
        assignment_id: assignment.into(),
        expires_at: NOW.get() + 60_000,
    }
}

fn full_actor() -> CustomerTimelineActor {
    actor(
        "user",
        "company",
        None,
        None,
        "support_agent",
        "assignment-support",
        &[
            "commerce.read",
            "support.read",
            "finance.read",
            "legal.read",
        ],
        &["field_service"],
    )
}

fn expired(mut who: CustomerTimelineActor) -> CustomerTimelineActor {
    who.expires_at = NOW.get();
    who
}

struct Entitlement(bool);

impl CustomerTimelineSupportEntitlement for Entitlement {
    type Error = BusinessError;
    fn support_history<'a>(
        &'a mut self,
        _company_id: &'a str,
    ) -> CustomerTimelineFuture<'a, bool, Self::Error> {
        Box::pin(async move { Ok(self.0) })
    }
}

struct PortalUnit<'a> {
    connection: &'a mut PgConnection,
}

impl CustomerPortalRepository for PortalUnit<'_> {
    type Error = PgTransactionError<BusinessError>;

    fn projection<'a>(
        &'a mut self,
        actor: &'a PortalCustomerActor,
        scope: &'a PortalPurchaseScope,
        now: i64,
        read_id: &'a str,
    ) -> PortalFuture<
        'a,
        Vec<erpx_customer_360_server::public::customer_portal::CustomerPortalItem>,
        Self::Error,
    > {
        Box::pin(async move {
            PgCustomerPortal::new(&mut *self.connection)
                .projection(actor, scope, now, read_id)
                .await
        })
    }

    fn replay<'a>(
        &'a mut self,
        key: &'a str,
    ) -> PortalFuture<'a, Option<PortalActionRow>, Self::Error> {
        Box::pin(async move {
            PgCustomerPortal::new(&mut *self.connection)
                .replay(key)
                .await
        })
    }

    fn binding<'a>(
        &'a mut self,
        binding_id: &'a str,
        email: &'a str,
    ) -> PortalFuture<'a, Option<PortalBinding>, Self::Error> {
        Box::pin(async move {
            PgCustomerPortal::new(&mut *self.connection)
                .binding(binding_id, email)
                .await
        })
    }

    fn identity<'a>(
        &'a mut self,
        binding_id: &'a str,
        actor: &'a PortalCustomerActor,
    ) -> PortalFuture<'a, bool, Self::Error> {
        Box::pin(async move {
            PgCustomerPortal::new(&mut *self.connection)
                .identity(binding_id, actor)
                .await
        })
    }

    fn existing<'a>(
        &'a mut self,
        binding_id: &'a str,
        action: PortalAction,
    ) -> PortalFuture<'a, Option<PortalActionRow>, Self::Error> {
        Box::pin(async move {
            PgCustomerPortal::new(&mut *self.connection)
                .existing(binding_id, action)
                .await
        })
    }

    fn record<'a>(
        &'a mut self,
        command: &'a PortalCommandFacts,
    ) -> PortalFuture<'a, (), Self::Error> {
        Box::pin(async move {
            PgCustomerPortal::new(&mut *self.connection)
                .record(command)
                .await
        })
    }
}

impl CustomerPortalSharedFiles for PortalUnit<'_> {
    type Error = PgTransactionError<BusinessError>;

    fn shared_files<'a>(
        &'a mut self,
        _actor: &'a PortalCustomerActor,
        binding_ids: &'a [String],
        _now: i64,
    ) -> PortalFuture<'a, BTreeMap<String, Vec<CustomerSharedFile>>, Self::Error> {
        Box::pin(async move {
            let mut out = BTreeMap::new();
            if binding_ids.iter().any(|id| id == "binding") {
                out.insert(
                    "binding".to_owned(),
                    vec![CustomerSharedFile {
                        link_id: "link-1".into(),
                        label: "Invoice PDF".into(),
                        preview_available: true,
                    }],
                );
            }
            Ok(out)
        })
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
        let name = format!("erpx_dev_rust_customerexit_{token}");
        let lease = format!("erpx-rust-customer-exit-test:{token}");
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

async fn seed(pool: &DatabasePool) {
    sqlx::raw_sql(
        "INSERT INTO organization_nodes(id,kind,slug,display_name,parent_id,company_id,branch_id,status,hierarchy_revision) VALUES ('company','company','company','Company',NULL,'company',NULL,'active',1),('branch','branch','branch','Branch','company','company',NULL,'active',1),('other-branch','branch','other-branch','Other branch','company','company',NULL,'active',1),('department','department','department','Department','branch','company','branch','active',1),('foreign','company','foreign','Foreign',NULL,'foreign',NULL,'active',1),('foreign-branch','branch','foreign-branch','Foreign branch','foreign','foreign',NULL,'active',1);",
    )
    .execute(pool.raw())
    .await
    .unwrap();
    sqlx::raw_sql(
        "INSERT INTO finance_charts(id,company_id,name,base_currency,accounting_basis,status,version,created_by,created_at,updated_at) VALUES ('chart','company','Chart','THB','IFRS','active',1,'owner',0,0); INSERT INTO finance_accounts(id,chart_id,company_id,code,name,category,currency,is_control,status,version,created_at,updated_at) VALUES ('acc-ar','chart','company','1100','Receivable','asset','THB',0,'active',1,0,0),('acc-rev','chart','company','4000','Revenue','revenue','THB',0,'active',1,0,0);",
    )
    .execute(pool.raw())
    .await
    .unwrap();
    sqlx::raw_sql(
        "INSERT INTO finance_parties(id,company_id,kind,code,name,currency,status,version,created_at,updated_at) VALUES ('customer','company','customer','C-001','Acme Customer','THB','active',1,10,10),('customer-b','company','customer','C-003','Beta Customer','THB','active',1,10,10),('unlinked','company','customer','C-002','Unlinked Customer','THB','active',1,10,10),('foreign-customer','foreign','customer','F-001','Foreign Customer','THB','active',1,10,10);",
    )
    .execute(pool.raw())
    .await
    .unwrap();
    sqlx::raw_sql(
        "INSERT INTO commerce_orders(id,company_id,branch_id,department_id,kind,number,party_id,warehouse_id,currency,order_date,due_date,note,state,subtotal_minor,tax_minor,version,created_by,created_at,updated_at) VALUES ('order-main','company','branch',NULL,'sales','SO-100','customer',NULL,'THB','2026-09-20','2026-09-23','Main','confirmed',100,0,1,'owner',100,100),('order-b','company','branch',NULL,'sales','SO-400','customer-b',NULL,'THB','2026-09-20','2026-09-23','Beta','confirmed',100,0,1,'owner',400,400),('order-other','company','other-branch',NULL,'sales','SO-200','customer',NULL,'THB','2026-09-20','2026-09-23','Other','confirmed',100,0,1,'owner',200,200),('order-dept','company','branch','department','sales','SO-300','customer',NULL,'THB','2026-09-20','2026-09-23','Dept','confirmed',100,0,1,'owner',300,300),('order-foreign','foreign','foreign-branch',NULL,'sales','FSO-1','foreign-customer',NULL,'THB','2026-09-20','2026-09-23','Foreign','confirmed',100,0,1,'owner',400,400);",
    )
    .execute(pool.raw())
    .await
    .unwrap();
    sqlx::raw_sql(
        "INSERT INTO finance_invoices(id,company_id,party_id,kind,invoice_number,invoice_date,due_date,currency,subtotal_minor,tax_minor,total_minor,outstanding_minor,debit_account_id,credit_account_id,status,version,created_by,created_at,updated_at) VALUES ('invoice-main','company','customer','receivable','INV-100','2026-09-20','2026-10-20','THB',100,0,100,100,'acc-ar','acc-rev','posted',3,'owner',110,110); INSERT INTO commerce_fulfillments(id,order_id,number,fulfillment_date,created_by,created_at,version) VALUES ('fulfillment-main','order-main','FUL-100','2026-09-21','owner',101,1); INSERT INTO commerce_returns(id,company_id,branch_id,order_id,fulfillment_id,invoice_id,kind,number,return_date,reason,status,subtotal_minor,tax_minor,total_minor,version,requested_by,created_at,updated_at) VALUES ('return-main','company','branch','order-main','fulfillment-main','invoice-main','customer_return','RET-100','2026-09-22','Synthetic return','posted',100,0,100,2,'owner',102,102);",
    )
    .execute(pool.raw())
    .await
    .unwrap();
    sqlx::raw_sql(
        "INSERT INTO customer_contact_notes(id,company_id,customer_id,order_id,channel,occurred_at,body,status,version,created_by,created_at,updated_at) VALUES ('note-main','company','customer','order-main','phone',103,'Synthetic contact','active',1,'owner',103,103),('note-other','company','customer','order-other','email',201,'Other contact','active',1,'owner',201,201),('note-dept','company','customer','order-dept','meeting',301,'Dept contact','active',1,'owner',301,301); INSERT INTO customer_contact_note_history(id,note_id,version,action,body,reason,actor_id,created_at) VALUES ('note-history-main','note-main',1,'create','Synthetic contact','Synthetic','owner',103),('note-history-other','note-other',1,'create','Other contact','Synthetic','owner',201),('note-history-dept','note-dept',1,'create','Dept contact','Synthetic','owner',301); INSERT INTO customer_followups(id,company_id,order_id,owner_id,due_date,next_action,status,version,created_by,created_at,updated_at) VALUES ('followup-main','company','order-main','owner','2026-09-24','Call customer','open',1,'owner',104,104); INSERT INTO customer_followup_events(id,followup_id,version,action,actor_id,owner_id,due_date,reason,created_at) VALUES ('followup-event-main','followup-main',1,'create','owner','owner','2026-09-24','Synthetic',104);",
    )
    .execute(pool.raw())
    .await
    .unwrap();
    sqlx::raw_sql(
        "INSERT INTO support_tickets(id,company_id,branch_id,department_id,order_id,customer_id,title,issue,owner_id,due_date,status,version,created_by,created_at,updated_at) VALUES ('ticket-main','company','branch',NULL,'order-main','customer','Synthetic support case','Synthetic issue','owner','2026-09-25','open',1,'owner',105,105); INSERT INTO support_ticket_events(id,ticket_id,version,action,actor_id,reason,owner_id,due_date,status,created_at,evidence_json) VALUES ('support-event-main','ticket-main',1,'create','owner','Synthetic','owner','2026-09-25','open',105,'{}'); INSERT INTO field_service_agreements(id,company_id,branch_id,department_id,customer_id,title,start_date,end_date,currency,visit_rate_minor,status,created_by,version,created_at,updated_at) VALUES ('agreement-main','company','branch',NULL,'customer','Synthetic agreement','2026-09-01','2027-09-01','THB',2500,'draft','owner',1,106,106); INSERT INTO field_service_agreement_events(id,agreement_id,version,action,actor_id,reason,status,created_at) VALUES ('agreement-event-main','agreement-main',1,'create','owner','Synthetic','draft',106); INSERT INTO field_service_orders(id,company_id,branch_id,department_id,ticket_id,ticket_version,agreement_id,agreement_version,issue,site,technician_id,status,version,created_by,created_at,updated_at) VALUES ('service-order-main','company','branch',NULL,'ticket-main',1,'agreement-main',1,'Synthetic issue','Synthetic site','technician','scheduled',1,'owner',107,107); INSERT INTO field_service_order_events(id,order_id,version,action,actor_id,reason,status,technician_id,details_json,created_at) VALUES ('service-order-event-main','service-order-main',1,'schedule','owner','Synthetic','scheduled','technician','{}',107);",
    )
    .execute(pool.raw())
    .await
    .unwrap();
    sqlx::raw_sql(
        "INSERT INTO legal_items(id,company_id,branch_id,department_id,kind,title,description,classification,country,jurisdiction,language,currency,timezone,priority,due_date,owner_id,created_by,state,version,created_at,updated_at) VALUES ('legal-internal','company','branch',NULL,'contract','Internal contract','Synthetic','internal','TH','TH','th','THB','Asia/Bangkok','normal','2026-10-01','owner','owner','active',1,108,108),('legal-confidential','company','branch',NULL,'contract','Confidential contract','Synthetic','confidential','TH','TH','th','THB','Asia/Bangkok','normal','2026-10-01','owner','owner','active',1,109,109); INSERT INTO legal_native_references(item_id,target_module,target_id,ordinal,created_by,created_at) VALUES ('legal-internal','commerce_order','order-main',0,'owner',108),('legal-confidential','commerce_order','order-main',0,'owner',109); INSERT INTO legal_events(id,item_id,action,actor_id,note,version,created_at) VALUES ('legal-event-internal','legal-internal','create','owner','Synthetic',1,108),('legal-event-confidential','legal-confidential','create','owner','Synthetic',1,109); INSERT INTO legal_members(item_id,user_id,access) VALUES ('legal-confidential','user','read');",
    )
    .execute(pool.raw())
    .await
    .unwrap();
    sqlx::raw_sql(
        "INSERT INTO crm_leads(id,company_id,branch_id,department_id,title,contact_name,contact_detail,source,brief,owner_id,due_date,status,version,created_by,created_at,updated_at) VALUES ('lead-main','company','branch',NULL,'Synthetic opportunity','Synthetic contact','Synthetic channel','Staff inquiry','Synthetic','owner','2026-11-20','qualified',2,'owner',111,111); INSERT INTO crm_opportunities(id,lead_id,customer_id,stage,expected_minor,currency,close_date,version,created_by,created_at,updated_at) VALUES ('opportunity-main','lead-main','customer','proposal',1500,'THB','2026-12-01',1,'owner',111,111); INSERT INTO crm_case_events(id,lead_id,opportunity_id,version,action,actor_id,reason,snapshot_json,created_at) VALUES ('crm-event-main','lead-main',NULL,1,'create','owner','Synthetic','{}',111); INSERT INTO crm_lead_activities(id,company_id,lead_id,activity_type,subject,details,owner_id,due_date,status,version,created_by,created_at,updated_at) VALUES ('crm-activity-main','company','lead-main','call','Synthetic call','Synthetic','owner','2026-11-21','open',1,'owner',112,112); INSERT INTO iam_members(company_id,user_id,principal_id,status,login_policy) VALUES ('company','user','principal-user','active','local'); INSERT INTO assignments(id,user_id,role,modules_json,company_id,branch_id,valid_from,valid_until,scope_kind,parent_id,source) VALUES ('assignment-support','user','support_agent','[]','company',NULL,0,9000000000000,'holding',NULL,'manual');",
    )
    .execute(pool.raw())
    .await
    .unwrap();
    sqlx::raw_sql(
        "INSERT INTO customer_access_bindings(id,company_id,order_id,customer_id,email,expires_at,status,reason,created_by,approved_by,version,created_at,updated_at) VALUES ('binding','company','order-main','customer','customer@example.test',2000,'approved','approved','creator','reviewer',2,100,100),('binding-expired','company','order-b','customer-b','customer@example.test',400,'approved','approved','creator','reviewer',1,100,100); INSERT INTO customer_access_identities(binding_id,user_id,email,bound_at) VALUES ('binding','portal-user','customer@example.test',100),('binding-expired','b-user','customer@example.test',100);",
    )
    .execute(pool.raw())
    .await
    .unwrap();
}

async fn directory(
    pool: &DatabasePool,
    who: CustomerTimelineActor,
    query: CustomerDirectoryQuery,
) -> Result<CustomerDirectoryPage, PgTransactionError<BusinessError>> {
    PgUnitOfWork::new(pool.clone())
        .run(TransactionOptions::default(), move |connection| {
            let who = who.clone();
            let query = query.clone();
            Box::pin(async move {
                lock_final_root_projection_sources(connection).await?;
                let mut repo = PgCustomerDirectoryRead::new(connection);
                customer_directory_page(&who, &query, &mut repo, NOW).await
            })
        })
        .await
}

async fn timeline(
    pool: &DatabasePool,
    who: CustomerTimelineActor,
    customer_id: &str,
    query: CustomerTimelineQuery,
    purchased: bool,
) -> Result<CustomerTimelinePage, PgTransactionError<BusinessError>> {
    let customer_id = customer_id.to_owned();
    PgUnitOfWork::new(pool.clone())
        .run(TransactionOptions::default(), move |connection| {
            let who = who.clone();
            let customer_id = customer_id.clone();
            let query = query.clone();
            Box::pin(async move {
                lock_final_root_projection_sources(connection).await?;
                let witness = inspect_final_root_projection_sources(connection).await?;
                let (agreement_events, order_events) = final_root_event_sql(&witness);
                let sources = FinalRootEventSources {
                    agreement_events,
                    order_events,
                };
                let mut repo = PgCustomerTimelineRead::with_sources(connection, sources);
                let mut entitlement = Entitlement(purchased);
                let page =
                    customer_timeline(&who, &customer_id, &query, &mut repo, &mut entitlement, NOW)
                        .await?;
                witness.require_current(connection).await?;
                Ok(page)
            })
        })
        .await
}

async fn portal(
    pool: &DatabasePool,
    who: PortalCustomerActor,
    scope: PortalPurchaseScope,
    read_id: &str,
) -> Result<CustomerPortalProjection, PgTransactionError<BusinessError>> {
    let read_id = read_id.to_owned();
    PgUnitOfWork::new(pool.clone())
        .run(TransactionOptions::default(), move |connection| {
            let who = who.clone();
            let scope = scope.clone();
            let read_id = read_id.clone();
            Box::pin(async move {
                let mut unit = PortalUnit { connection };
                erpx_customer_360_server::public::customer_portal::customer_portal_projection(
                    &who, &scope, &mut unit, PORTAL_NOW, &read_id,
                )
                .await
            })
        })
        .await
}

fn portal_actor(user: &str, email: &str) -> PortalCustomerActor {
    PortalCustomerActor::new(user, email, None).unwrap()
}

fn ids(page: &CustomerDirectoryPage) -> Vec<&str> {
    page.items.iter().map(|e| e.id.as_str()).collect()
}

#[test]
fn directory_read_allowed_denied_missing_and_reread() {
    with_database(|pool| {
        Box::pin(async move {
            migrate(&pool).await;
            seed(&pool).await;
            let who = actor(
                "user",
                "company",
                None,
                None,
                "sales_manager",
                "assignment",
                &["commerce.read"],
                &[],
            );
            let page = directory(&pool, who.clone(), CustomerDirectoryQuery::default())
                .await
                .unwrap();
            assert_eq!(ids(&page), ["customer", "customer-b"]);
            assert_eq!(page.items[0].name, "Acme Customer");
            assert_eq!(page.items[0].code, "C-001");
            assert_eq!(page.items[1].name, "Beta Customer");
            assert_eq!(page.items[1].code, "C-003");
            assert!(!page.has_more);
            assert_eq!(page.next_cursor, None);
            let first = directory(
                &pool,
                who.clone(),
                CustomerDirectoryQuery {
                    cursor: None,
                    limit: Some(1),
                },
            )
            .await
            .unwrap();
            assert_eq!(ids(&first), ["customer"]);
            assert!(first.has_more);
            let cursor = first.next_cursor.clone().unwrap();
            let second = directory(
                &pool,
                who.clone(),
                CustomerDirectoryQuery {
                    cursor: Some(cursor),
                    limit: Some(1),
                },
            )
            .await
            .unwrap();
            assert_eq!(ids(&second), ["customer-b"]);
            assert!(!second.has_more);
            assert_eq!(second.next_cursor, None);
            let branch_who = actor(
                "user",
                "company",
                Some("branch"),
                None,
                "sales_manager",
                "assignment",
                &["commerce.read"],
                &[],
            );
            assert_eq!(
                ids(
                    &directory(&pool, branch_who, CustomerDirectoryQuery::default())
                        .await
                        .unwrap()
                ),
                ["customer", "customer-b"]
            );
            let foreign_who = actor(
                "user",
                "foreign",
                None,
                None,
                "sales_manager",
                "assignment",
                &["commerce.read"],
                &[],
            );
            assert_eq!(
                ids(
                    &directory(&pool, foreign_who, CustomerDirectoryQuery::default())
                        .await
                        .unwrap()
                ),
                ["foreign-customer"]
            );
            denied(
                directory(
                    &pool,
                    actor(
                        "user",
                        "company",
                        None,
                        None,
                        "sales_manager",
                        "assignment",
                        &[],
                        &[],
                    ),
                    CustomerDirectoryQuery::default(),
                )
                .await,
                "CUSTOMER_DIRECTORY_PERMISSION_REQUIRED",
                FailureKind::Forbidden,
            );
            denied(
                directory(
                    &pool,
                    expired(who.clone()),
                    CustomerDirectoryQuery::default(),
                )
                .await,
                "WORK_CONTEXT_CHANGED",
                FailureKind::Conflict,
            );
            denied(
                directory(
                    &pool,
                    who.clone(),
                    CustomerDirectoryQuery {
                        cursor: Some("bogus-cursor".into()),
                        limit: None,
                    },
                )
                .await,
                "CUSTOMER_DIRECTORY_CURSOR_INVALID",
                FailureKind::InvalidInput,
            );
            denied(
                directory(
                    &pool,
                    who.clone(),
                    CustomerDirectoryQuery {
                        cursor: None,
                        limit: Some(0),
                    },
                )
                .await,
                "CUSTOMER_DIRECTORY_LIMIT_INVALID",
                FailureKind::InvalidInput,
            );
            let ghost = directory(
                &pool,
                actor(
                    "user",
                    "ghostco",
                    None,
                    None,
                    "sales_manager",
                    "assignment",
                    &["commerce.read"],
                    &[],
                ),
                CustomerDirectoryQuery::default(),
            )
            .await
            .unwrap();
            assert!(ghost.items.is_empty());
            assert!(!ghost.has_more);
            let reread = directory(&pool, who.clone(), CustomerDirectoryQuery::default())
                .await
                .unwrap();
            assert_eq!(reread, page);
            sqlx::query("UPDATE finance_parties SET name='Beta Renamed' WHERE id='customer-b'")
                .execute(pool.raw())
                .await
                .unwrap();
            let renamed = directory(&pool, who, CustomerDirectoryQuery::default())
                .await
                .unwrap();
            assert_eq!(ids(&renamed), ["customer", "customer-b"]);
            assert_eq!(renamed.items[1].name, "Beta Renamed");
            assert_eq!(renamed.items[0].name, "Acme Customer");
        })
    });
}

#[test]
fn timeline_read_allowed_denied_missing_and_reread() {
    with_database(|pool| {
        Box::pin(async move {
            migrate(&pool).await;
            seed(&pool).await;
            let who = full_actor();
            let page = timeline(
                &pool,
                who.clone(),
                "customer",
                CustomerTimelineQuery::default(),
                true,
            )
            .await
            .unwrap();
            assert_eq!(page.customer.id, "customer");
            assert_eq!(page.customer.name, "Acme Customer");
            assert_eq!(page.customer.code, "C-001");
            assert_eq!(page.items.len(), 17);
            assert_eq!(
                page.coverage,
                vec![
                    "Sales quotations/orders",
                    "Fulfillments and customer returns",
                    "Internal contact history",
                    "Customer follow-up history",
                    "Qualified CRM lead/opportunity history",
                    "CRM follow-up activities",
                    "Support case history",
                    "Field Service agreements and visits",
                    "Finance invoice status",
                    "Legal records linked to orders",
                ]
            );
            let item_ids: Vec<&str> = page.items.iter().map(|i| i.id.as_str()).collect();
            assert_eq!(
                item_ids,
                vec![
                    "contact:note-history-dept",
                    "order:order-dept",
                    "contact:note-history-other",
                    "order:order-other",
                    "crm-activity:crm-activity-main",
                    "crm:crm-event-main",
                    "invoice:invoice-main",
                    "legal:legal-event-confidential",
                    "legal:legal-event-internal",
                    "service-order:service-order-event-main",
                    "service-agreement:agreement-event-main",
                    "support:support-event-main",
                    "followup:followup-event-main",
                    "contact:note-history-main",
                    "return:return-main",
                    "fulfillment:fulfillment-main",
                    "order:order-main",
                ]
            );
            assert_eq!(page.items[6].title, "Invoice · INV-100");
            assert_eq!(page.items[6].status, "posted");
            assert_eq!(page.items[6].version, 3);
            assert_eq!(page.items[16].title, "sales · SO-100");
            assert_eq!(
                page.limitations,
                "Internal staff projection. Source records remain authoritative. Order/return entries show their latest state, not a complete transition log. Field Service, Finance and Legal entries show scoped source state; Portal and customer-authority records are not included."
            );
            let reread = timeline(
                &pool,
                who.clone(),
                "customer",
                CustomerTimelineQuery::default(),
                true,
            )
            .await
            .unwrap();
            assert_eq!(
                serde_json::to_value(&reread).unwrap(),
                serde_json::to_value(&page).unwrap()
            );
            let unpurchased = timeline(
                &pool,
                who.clone(),
                "customer",
                CustomerTimelineQuery::default(),
                false,
            )
            .await
            .unwrap();
            assert!(
                unpurchased
                    .items
                    .iter()
                    .all(|i| !i.id.starts_with("support:"))
            );
            assert!(!unpurchased.coverage.contains(&"Support case history"));
            let plain = actor(
                "user",
                "company",
                None,
                None,
                "sales_manager",
                "assignment",
                &["commerce.read"],
                &[],
            );
            let plain_page = timeline(
                &pool,
                plain.clone(),
                "customer",
                CustomerTimelineQuery::default(),
                true,
            )
            .await
            .unwrap();
            assert_eq!(plain_page.customer.id, "customer");
            for prefix in ["invoice:", "legal:", "support:", "service-"] {
                assert!(
                    plain_page.items.iter().all(|i| !i.id.starts_with(prefix)),
                    "plain actor leaked {prefix}"
                );
            }
            denied(
                timeline(
                    &pool,
                    actor(
                        "user",
                        "company",
                        None,
                        None,
                        "support_agent",
                        "assignment-support",
                        &[],
                        &["field_service"],
                    ),
                    "customer",
                    CustomerTimelineQuery::default(),
                    true,
                )
                .await,
                "CUSTOMER_TIMELINE_PERMISSION_REQUIRED",
                FailureKind::Forbidden,
            );
            denied(
                timeline(
                    &pool,
                    expired(who.clone()),
                    "customer",
                    CustomerTimelineQuery::default(),
                    true,
                )
                .await,
                "WORK_CONTEXT_CHANGED",
                FailureKind::Conflict,
            );
            denied(
                timeline(
                    &pool,
                    who.clone(),
                    "ghost-customer",
                    CustomerTimelineQuery::default(),
                    true,
                )
                .await,
                "CUSTOMER_TIMELINE_NOT_FOUND",
                FailureKind::NotFound,
            );
            denied(
                timeline(
                    &pool,
                    actor(
                        "user",
                        "foreign",
                        None,
                        None,
                        "support_agent",
                        "assignment-support",
                        &[
                            "commerce.read",
                            "support.read",
                            "finance.read",
                            "legal.read",
                        ],
                        &["field_service"],
                    ),
                    "customer",
                    CustomerTimelineQuery::default(),
                    true,
                )
                .await,
                "CUSTOMER_TIMELINE_NOT_FOUND",
                FailureKind::NotFound,
            );
            denied(
                timeline(
                    &pool,
                    who.clone(),
                    "",
                    CustomerTimelineQuery::default(),
                    true,
                )
                .await,
                "CUSTOMER_TIMELINE_CUSTOMER_INVALID",
                FailureKind::InvalidInput,
            );
            sqlx::query("UPDATE finance_parties SET name='Acme Renamed' WHERE id='customer'")
                .execute(pool.raw())
                .await
                .unwrap();
            let renamed = timeline(
                &pool,
                who,
                "customer",
                CustomerTimelineQuery::default(),
                true,
            )
            .await
            .unwrap();
            assert_eq!(renamed.customer.name, "Acme Renamed");
            assert_eq!(renamed.items.len(), 17);
        })
    });
}

#[test]
fn portal_projection_allowed_denied_missing_and_reread() {
    with_database(|pool| {
        Box::pin(async move {
            migrate(&pool).await;
            seed(&pool).await;
            let who = portal_actor("portal-user", "customer@example.test");
            let first = portal(
                &pool,
                who.clone(),
                PortalPurchaseScope::disabled(),
                "read-1",
            )
            .await
            .unwrap();
            assert_eq!(first.projection_version, "customer-order-v1");
            assert_eq!(first.items.len(), 1);
            let item = &first.items[0];
            assert_eq!(item.binding_id, "binding");
            assert_eq!(item.binding_version, 2);
            assert_eq!(item.order_id, "order-main");
            assert_eq!(item.number, "SO-100");
            assert_eq!(item.kind, "sales");
            assert_eq!(item.state, "confirmed");
            assert_eq!(item.due_date, "2026-09-23");
            assert_eq!(item.currency, "THB");
            assert_eq!(item.updated_at, 100);
            assert_eq!(item.fulfillments.len(), 1);
            assert_eq!(item.fulfillments[0].number, "FUL-100");
            assert_eq!(item.fulfillments[0].created_at, 101);
            assert!(item.fulfillments[0].recorded);
            assert!(item.actions.is_empty());
            assert_eq!(item.shared_files.len(), 1);
            assert_eq!(item.shared_files[0].link_id, "link-1");
            assert_eq!(item.shared_files[0].label, "Invoice PDF");
            assert!(item.shared_files[0].preview_available);
            assert_eq!(item.purchase, None);
            assert_eq!(item.support_threads, None);
            let wire = serde_json::to_value(&first).unwrap();
            let wire_item = &wire["items"][0];
            assert_eq!(wire_item["binding_id"], "binding");
            assert_eq!(wire_item["number"], "SO-100");
            assert_eq!(wire_item["kind"], "sales");
            assert_eq!(wire_item["state"], "confirmed");
            assert_eq!(wire_item["due_date"], "2026-09-23");
            assert_eq!(wire_item["currency"], "THB");
            assert_eq!(wire_item["sharedFiles"].as_array().unwrap().len(), 1);
            let picked = first.items.iter().find(|i| i.binding_id == "binding");
            assert_eq!(picked.map(|i| i.order_id.as_str()), Some("order-main"));
            assert!(
                first
                    .items
                    .iter()
                    .find(|i| i.binding_id == "binding-missing")
                    .is_none()
            );
            let enforced = portal(
                &pool,
                who.clone(),
                PortalPurchaseScope::enforced(vec!["company".into()]).unwrap(),
                "read-2",
            )
            .await
            .unwrap();
            assert_eq!(enforced.items.len(), 1);
            assert_eq!(enforced.items[0].binding_id, "binding");
            let other = portal(
                &pool,
                portal_actor("other-user", "customer@example.test"),
                PortalPurchaseScope::disabled(),
                "read-3",
            )
            .await
            .unwrap();
            assert!(other.items.is_empty());
            let wrong_email = portal(
                &pool,
                portal_actor("portal-user", "wrong@example.test"),
                PortalPurchaseScope::disabled(),
                "read-4",
            )
            .await
            .unwrap();
            assert!(wrong_email.items.is_empty());
            let foreign_scope = portal(
                &pool,
                who.clone(),
                PortalPurchaseScope::enforced(vec!["foreign".into()]).unwrap(),
                "read-5",
            )
            .await
            .unwrap();
            assert!(foreign_scope.items.is_empty());
            let expired_only = portal(
                &pool,
                portal_actor("b-user", "customer@example.test"),
                PortalPurchaseScope::disabled(),
                "read-6",
            )
            .await
            .unwrap();
            assert!(expired_only.items.is_empty());
            denied(
                portal(&pool, who.clone(), PortalPurchaseScope::disabled(), "").await,
                "CUSTOMER_PORTAL_PROJECTION_INVALID",
                FailureKind::Unavailable,
            );
            let reread_first = portal(
                &pool,
                who.clone(),
                PortalPurchaseScope::disabled(),
                "read-7",
            )
            .await
            .unwrap();
            let reread_second = portal(
                &pool,
                who.clone(),
                PortalPurchaseScope::disabled(),
                "read-8",
            )
            .await
            .unwrap();
            assert_eq!(reread_second, reread_first);
            assert_eq!(reread_first.items[0].state, "confirmed");
            sqlx::query("UPDATE commerce_orders SET state='fulfilled' WHERE id='order-main'")
                .execute(pool.raw())
                .await
                .unwrap();
            let after_update = portal(&pool, who, PortalPurchaseScope::disabled(), "read-9")
                .await
                .unwrap();
            assert_eq!(after_update.items.len(), 1);
            assert_eq!(after_update.items[0].state, "fulfilled");
            assert_eq!(after_update.items[0].binding_id, "binding");
            let reads: i64 = sqlx::query_scalar(
                "SELECT count(*) FROM customer_access_reads WHERE binding_id='binding'",
            )
            .fetch_one(pool.raw())
            .await
            .unwrap();
            assert_eq!(reads, 5);
        })
    });
}
