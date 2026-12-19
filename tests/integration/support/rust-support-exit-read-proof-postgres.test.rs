use erpx_platform_runtime_server::public::postgres::{
    DatabaseConfig, DatabasePool, MigrationTrack, PgTransactionError, PgUnitOfWork, PoolLimits,
    TransactionOptions, connect_pool, load_migrations, migrate_database,
};
use erpx_platform_shared_server::public::{BusinessError, CompanyId};
use erpx_support_server::public::support_ticket_read::{
    SupportReadScope, SupportSlaPolicyRecord, SupportSlaTicketRecord, SupportTicketWorkspaceRow,
    read_incident_detail, read_incident_workspace, read_session_workspace, read_sla_alerts,
    read_sla_policy_records, read_sla_tickets, read_ticket_detail, read_ticket_workspace,
};
use serde_json::Value;
use sqlx::{AssertSqlSafe, Connection, PgConnection, Row, postgres::PgConnectOptions};
use std::{
    str::FromStr,
    sync::atomic::{AtomicU64, Ordering},
    time::Duration,
};

fn denied_persistence<T: std::fmt::Debug>(
    result: Result<T, PgTransactionError<BusinessError>>,
    code: &str,
) {
    match result.unwrap_err() {
        PgTransactionError::Persistence(error) => assert_eq!(error.code, code),
        other => panic!("expected a persistence failure, got {other:?}"),
    }
}

fn scope(
    company: &str,
    user: &str,
    assignment: &str,
    role: &str,
    branch: Option<&str>,
    department: Option<&str>,
) -> SupportReadScope {
    SupportReadScope {
        company_id: CompanyId::new(company).unwrap(),
        branch_id: branch.map(str::to_owned),
        department_id: department.map(str::to_owned),
        user_id: user.to_owned(),
        assignment_id: assignment.to_owned(),
        role: role.to_owned(),
        support_read: true,
        records_read: true,
        support_create: true,
        support_work: true,
        support_manage: role == "custom_support_manager",
        commerce_read: true,
    }
}

fn agent() -> SupportReadScope {
    scope("company", "agent", "assign-agent", "custom_support_agent", None, None)
}

fn manager() -> SupportReadScope {
    scope(
        "company",
        "manager",
        "assign-manager",
        "custom_support_manager",
        None,
        None,
    )
}

fn foreign() -> SupportReadScope {
    scope(
        "foreign",
        "foreign-agent",
        "assign-foreign",
        "custom_support_agent",
        None,
        None,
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
         ('company','company','company','Company',NULL,'company',NULL,'active',1),\
         ('foreign','company','foreign','Foreign',NULL,'foreign',NULL,'active',1),\
         ('branch','branch','branch','Branch',NULL,'company',NULL,'active',1),\
         ('branch-two','branch','branch-two','Second branch',NULL,'company',NULL,'active',1),\
         ('dept-1','department','dept-1','Department one','branch','company','branch','active',1),\
         ('dept-2','department','dept-2','Department two','branch-two','company','branch-two','active',1),\
         ('foreign-branch','branch','foreign-branch','Foreign branch',NULL,'foreign',NULL,'active',1),\
         ('foreign-dept','department','foreign-dept','Foreign department','foreign-branch','foreign','foreign-branch','active',1);\
         INSERT INTO iam_roles(company_id,id,name,built_in,published_revision,status)VALUES\
          ('*','custom_support_agent','Synthetic Support agent',false,1,'active'),\
          ('*','custom_support_manager','Synthetic Support manager',false,1,'active');\
         INSERT INTO iam_role_revisions(company_id,role_id,revision,permissions_json,grantable_json,scopes_json,created_by,created_at)VALUES\
          ('*','custom_support_agent',1,'[\"records.read\",\"records.write\",\"support.read\",\"support.create\",\"support.work\",\"commerce.read\",\"module.support.read\"]','[]','[\"holding\",\"branch\",\"department\"]','synthetic-fixture',0),\
          ('*','custom_support_manager',1,'[\"records.read\",\"records.write\",\"support.read\",\"support.create\",\"support.work\",\"support.manage\",\"commerce.read\",\"module.support.read\"]','[]','[\"holding\",\"branch\",\"department\"]','synthetic-fixture',0);\
         INSERT INTO hr_people(id,user_id,company_id,legal_name,country_code,status,version,created_by,created_at,updated_at)VALUES\
          ('person-agent','agent','company','Agent Person','TH','active',1,'fixture',0,0),\
          ('person-manager','manager','company','Manager Person','TH','active',1,'fixture',0,0),\
          ('person-foreign','foreign-agent','foreign','Foreign Agent','US','active',1,'fixture',0,0);\
         INSERT INTO hr_engagements(id,person_id,company_id,worker_type,employment_type,status,start_date,end_date,job_title,currency,version,created_by,created_at,updated_at)VALUES\
          ('engagement-agent','person-agent','company','employee','salaried','active','2020-01-01',NULL,'Support','THB',1,'fixture',0,0),\
          ('engagement-manager','person-manager','company','employee','salaried','active','2020-01-01',NULL,'Support','THB',1,'fixture',0,0),\
          ('engagement-foreign','person-foreign','foreign','employee','salaried','active','2020-01-01',NULL,'Support','USD',1,'fixture',0,0);\
         INSERT INTO iam_members(company_id,user_id,principal_id,person_id,status,login_policy,version)VALUES\
          ('company','agent','local:agent','person-agent','active','local',1),\
          ('company','manager','local:manager','person-manager','active','local',1),\
          ('foreign','foreign-agent','local:foreign-agent','person-foreign','active','local',1);\
         INSERT INTO assignments(id,user_id,role,modules_json,company_id,valid_from,valid_until,version,scope_kind,scope_node_id)VALUES\
          ('assign-agent','agent','custom_support_agent','[\"support\"]','company',0,9007199254740991,3,'holding',NULL),\
          ('assign-branch','agent','custom_support_agent','[\"support\"]','company',0,9007199254740991,3,'branch','branch'),\
          ('assign-expired','agent','custom_support_agent','[\"support\"]','company',0,1,3,'holding',NULL),\
          ('assign-manager','manager','custom_support_manager','[\"support\"]','company',0,9007199254740991,3,'holding',NULL),\
          ('assign-foreign','foreign-agent','custom_support_agent','[\"support\"]','foreign',0,9007199254740991,3,'holding',NULL);\
         INSERT INTO finance_parties(id,company_id,kind,code,name,currency,created_at,updated_at)VALUES\
          ('party-1','company','customer','CUS-1','Support Customer','THB',0,0),\
          ('party-foreign','foreign','customer','CUS-F','Foreign Customer','THB',0,0);\
         INSERT INTO commerce_warehouses(id,company_id,branch_id,code,name,status,version)VALUES\
          ('warehouse-1','company','branch','WH-1','Support Warehouse','active',1),\
          ('warehouse-foreign','foreign','foreign-branch','WH-F','Foreign Warehouse','active',1);\
         INSERT INTO commerce_orders(id,company_id,branch_id,department_id,kind,number,party_id,warehouse_id,currency,order_date,due_date,state,subtotal_minor,tax_minor,version,created_by,created_at,updated_at)VALUES\
          ('order-1','company','branch','dept-1','sales','SO-1','party-1','warehouse-1','THB','2026-11-01','2026-11-10','confirmed',0,0,1,'agent',0,0),\
          ('order-foreign','foreign','foreign-branch','foreign-dept','sales','SO-F','party-foreign','warehouse-foreign','THB','2026-11-01','2026-11-10','confirmed',0,0,1,'foreign-agent',0,0);\
         INSERT INTO support_sla_policies(id,company_id,name,policy_json,status,version,created_by,approved_by,approved_at,created_at,updated_at)VALUES\
          ('policy-1','company','Working time','{\"calendar\":{\"timezone\":\"Asia/Bangkok\",\"weekdays\":[1,2,3,4,5],\"opensAtMinute\":540,\"closesAtMinute\":1020,\"holidays\":[]},\"targetMinutes\":60,\"pauseWhileWaiting\":true}','approved',1,'agent','manager',0,0,0),\
          ('policy-foreign','foreign','Foreign time','{\"calendar\":{\"timezone\":\"Asia/Bangkok\",\"weekdays\":[1,2,3,4,5],\"opensAtMinute\":540,\"closesAtMinute\":1020,\"holidays\":[]},\"targetMinutes\":60,\"pauseWhileWaiting\":true}','approved',1,'foreign-agent','foreign-manager',0,0,0);\
         INSERT INTO support_tickets(id,company_id,branch_id,department_id,title,issue,owner_id,due_date,status,blocked_reason,resolution,version,created_by,created_at,updated_at,source_kind)VALUES\
          ('ticket-1','company','branch','dept-1','Printer offline','The front desk printer is offline.','agent','2026-11-10','open',NULL,NULL,1,'agent',100,300,'general'),\
          ('ticket-2','company','branch-two','dept-2','Lobby display offline','The lobby display does not show the schedule.','agent','2026-11-11','in_progress',NULL,NULL,2,'agent',110,310,'general'),\
          ('ticket-foreign','foreign','foreign-branch','foreign-dept','Foreign ticket','This row must never cross the Company.','foreign-agent','2026-11-12','open',NULL,NULL,1,'foreign-agent',120,300,'general');\
         INSERT INTO support_tickets(id,company_id,branch_id,department_id,order_id,customer_id,title,issue,owner_id,due_date,status,version,created_by,created_at,updated_at,source_kind)VALUES\
          ('ticket-order','company','branch','dept-1','order-1','party-1','Order case','The ordered display stopped working.','agent','2026-11-15','open',1,'agent',140,320,'sales_order'),\
          ('ticket-order-foreign','foreign','foreign-branch','foreign-dept','order-foreign','party-foreign','Foreign order case','This row must never cross the Company.','foreign-agent','2026-11-16','open',1,'foreign-agent',150,310,'sales_order');\
         INSERT INTO support_tickets(id,company_id,branch_id,department_id,title,issue,owner_id,due_date,status,version,created_by,created_at,updated_at,source_kind,sla_policy_id,sla_policy_version,sla_clock_json)VALUES\
          ('ticket-sla','company','branch','dept-1','Clock case','Resolution target is attached.','agent','2026-11-16','open',1,'agent',160,330,'general','policy-1',1,'{\"snapshot\":{\"calendar\":{\"timezone\":\"Asia/Bangkok\",\"weekdays\":[1,2,3,4,5],\"opensAtMinute\":540,\"closesAtMinute\":1020,\"holidays\":[]},\"targetMinutes\":60,\"pauseWhileWaiting\":true},\"remainingMs\":3600000,\"startedAt\":0,\"dueAt\":9999999999999,\"state\":\"running\",\"breachedAt\":null}'::jsonb),\
          ('ticket-sla-foreign','foreign','foreign-branch','foreign-dept','Foreign clock case','Resolution target is attached.','foreign-agent','2026-11-17','open',1,'foreign-agent',170,320,'general','policy-foreign',1,'{\"snapshot\":{\"calendar\":{\"timezone\":\"Asia/Bangkok\",\"weekdays\":[1,2,3,4,5],\"opensAtMinute\":540,\"closesAtMinute\":1020,\"holidays\":[]},\"targetMinutes\":60,\"pauseWhileWaiting\":true},\"remainingMs\":3600000,\"startedAt\":0,\"dueAt\":9999999999999,\"state\":\"running\",\"breachedAt\":null}'::jsonb);\
         INSERT INTO support_incidents(id,company_id,branch_id,department_id,title,impact,severity,owner_id,due_date,status,version,created_by,created_at,updated_at)VALUES\
          ('incident-1','company','branch','dept-1','Shared printer outage','Several cases share the same printer','normal','manager','2026-11-20','open',1,'manager',0,100),\
          ('incident-2','company','branch-two','dept-2','Branch two outage','Only the second branch is affected','high','agent','2026-11-21','open',1,'agent',0,110),\
          ('incident-foreign','foreign','foreign-branch','foreign-dept','Foreign incident','This row must never cross the Company','normal','foreign-agent','2026-11-22','open',1,'foreign-agent',0,100);\
         INSERT INTO support_sessions(id,company_id,branch_id,department_id,ticket_id,ticket_version,requested_for,reason,expires_at,status,created_by,reviewed_by,reviewed_at,revoked_by,revoked_at,version,created_at,updated_at)VALUES\
          ('session-1','company','branch','dept-1','ticket-order',1,'agent','Temporary customer context',9007199254740991,'pending','manager',NULL,NULL,NULL,NULL,1,100,100),\
          ('session-foreign','foreign','foreign-branch','foreign-dept','ticket-order-foreign',1,'foreign-agent','Foreign customer context',9007199254740991,'pending','foreign-agent',NULL,NULL,NULL,NULL,1,100,100);\
         INSERT INTO support_sla_alerts(id,ticket_id,source_version,breached_at,detected_at,version,acknowledged_by,acknowledged_at,reason)VALUES\
          ('alert-1','ticket-sla',1,100,100,1,NULL,NULL,NULL),\
          ('alert-foreign','ticket-sla-foreign',1,100,100,1,NULL,NULL,NULL);",
    )
    .execute(pool.raw())
    .await
    .unwrap();
}

async fn ticket_rows(
    pool: &DatabasePool,
    current: SupportReadScope,
) -> Result<Vec<SupportTicketWorkspaceRow>, PgTransactionError<BusinessError>> {
    PgUnitOfWork::new(pool.clone())
        .run::<Vec<SupportTicketWorkspaceRow>, BusinessError, _>(
            TransactionOptions::default(),
            move |connection| {
                let current = current.clone();
                Box::pin(async move { read_ticket_workspace(&mut *connection, &current).await })
            },
        )
        .await
}

async fn ticket_detail(
    pool: &DatabasePool,
    current: SupportReadScope,
    id: &str,
) -> Result<Option<Value>, PgTransactionError<BusinessError>> {
    let id = id.to_owned();
    PgUnitOfWork::new(pool.clone())
        .run::<Option<Value>, BusinessError, _>(
            TransactionOptions::default(),
            move |connection| {
                let current = current.clone();
                let id = id.clone();
                Box::pin(async move { read_ticket_detail(&mut *connection, &current, &id).await })
            },
        )
        .await
}

async fn incident_rows(
    pool: &DatabasePool,
    current: SupportReadScope,
) -> Result<Vec<Value>, PgTransactionError<BusinessError>> {
    PgUnitOfWork::new(pool.clone())
        .run::<Vec<Value>, BusinessError, _>(
            TransactionOptions::default(),
            move |connection| {
                let current = current.clone();
                Box::pin(async move { read_incident_workspace(&mut *connection, &current).await })
            },
        )
        .await
}

async fn incident_detail(
    pool: &DatabasePool,
    current: SupportReadScope,
    id: &str,
) -> Result<Option<Value>, PgTransactionError<BusinessError>> {
    let id = id.to_owned();
    PgUnitOfWork::new(pool.clone())
        .run::<Option<Value>, BusinessError, _>(
            TransactionOptions::default(),
            move |connection| {
                let current = current.clone();
                let id = id.clone();
                Box::pin(async move { read_incident_detail(&mut *connection, &current, &id).await })
            },
        )
        .await
}

async fn session_rows(
    pool: &DatabasePool,
    current: SupportReadScope,
) -> Result<Vec<Value>, PgTransactionError<BusinessError>> {
    PgUnitOfWork::new(pool.clone())
        .run::<Vec<Value>, BusinessError, _>(
            TransactionOptions::default(),
            move |connection| {
                let current = current.clone();
                Box::pin(async move { read_session_workspace(&mut *connection, &current).await })
            },
        )
        .await
}

async fn sla_policy_rows(
    pool: &DatabasePool,
    company: &str,
    user: &str,
) -> Result<Vec<SupportSlaPolicyRecord>, PgTransactionError<BusinessError>> {
    let company = CompanyId::new(company).unwrap();
    let user = user.to_owned();
    PgUnitOfWork::new(pool.clone())
        .run::<Vec<SupportSlaPolicyRecord>, BusinessError, _>(
            TransactionOptions::default(),
            move |connection| {
                let company = company.clone();
                let user = user.clone();
                Box::pin(async move {
                    read_sla_policy_records(&mut *connection, &company, &user).await
                })
            },
        )
        .await
}

async fn sla_ticket_rows(
    pool: &DatabasePool,
    current: SupportReadScope,
) -> Result<Vec<SupportSlaTicketRecord>, PgTransactionError<BusinessError>> {
    PgUnitOfWork::new(pool.clone())
        .run::<Vec<SupportSlaTicketRecord>, BusinessError, _>(
            TransactionOptions::default(),
            move |connection| {
                let current = current.clone();
                Box::pin(async move { read_sla_tickets(&mut *connection, &current).await })
            },
        )
        .await
}

async fn sla_alert_rows(
    pool: &DatabasePool,
    current: SupportReadScope,
) -> Result<Vec<Value>, PgTransactionError<BusinessError>> {
    PgUnitOfWork::new(pool.clone())
        .run::<Vec<Value>, BusinessError, _>(
            TransactionOptions::default(),
            move |connection| {
                let current = current.clone();
                Box::pin(async move { read_sla_alerts(&mut *connection, &current).await })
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
        let lease = format!("erpx-rust-support-exit-test:{token}");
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
fn ticket_workspace_read_allowed_denied_missing_and_reread() {
    with_database(|pool| {
        Box::pin(async move {
            setup(&pool).await;
            let rows = ticket_rows(&pool, agent()).await.unwrap();
            assert_eq!(
                rows.iter().map(|row| row.id.as_str()).collect::<Vec<_>>(),
                vec!["ticket-sla", "ticket-order", "ticket-2", "ticket-1"]
            );
            let main = rows.iter().find(|row| row.id == "ticket-1").unwrap();
            assert_eq!(main.title, "Printer offline");
            assert_eq!(main.status, "open");
            assert_eq!(main.owner_id.as_deref(), Some("agent"));
            assert_eq!(main.due_date.as_deref(), Some("2026-11-10"));
            assert_eq!(main.version, 1);
            assert_eq!(main.updated_at, 300);
            assert_eq!(main.source_kind, "general");
            let reread = ticket_rows(&pool, agent()).await.unwrap();
            assert_eq!(reread, rows);
            let branched = ticket_rows(
                &pool,
                scope(
                    "company",
                    "agent",
                    "assign-branch",
                    "custom_support_agent",
                    Some("branch"),
                    None,
                ),
            )
            .await
            .unwrap();
            assert_eq!(
                branched.iter().map(|row| row.id.as_str()).collect::<Vec<_>>(),
                vec!["ticket-sla", "ticket-order", "ticket-1"]
            );
            let foreign_rows = ticket_rows(&pool, foreign()).await.unwrap();
            assert_eq!(
                foreign_rows
                    .iter()
                    .map(|row| row.id.as_str())
                    .collect::<Vec<_>>(),
                vec!["ticket-sla-foreign", "ticket-order-foreign", "ticket-foreign"]
            );
            assert!(
                ticket_rows(
                    &pool,
                    scope("ghost", "agent", "assign-agent", "custom_support_agent", None, None),
                )
                .await
                .unwrap()
                .is_empty()
            );
            assert!(
                ticket_rows(
                    &pool,
                    scope(
                        "company",
                        "manager",
                        "assign-agent",
                        "custom_support_agent",
                        None,
                        None,
                    ),
                )
                .await
                .unwrap()
                .is_empty()
            );
            assert!(
                ticket_rows(
                    &pool,
                    scope(
                        "company",
                        "agent",
                        "assign-expired",
                        "custom_support_agent",
                        None,
                        None,
                    ),
                )
                .await
                .unwrap()
                .is_empty()
            );
            let mut loose = pool.raw().acquire().await.unwrap();
            denied_persistence(
                read_ticket_workspace(&mut loose, &agent()).await,
                "SUPPORT_SERIALIZABLE_REQUIRED",
            );
            sqlx::query(
                "UPDATE support_tickets SET title='Printer offline renamed',updated_at=400 WHERE id='ticket-1'",
            )
            .execute(pool.raw())
            .await
            .unwrap();
            let after = ticket_rows(&pool, agent()).await.unwrap();
            assert_eq!(after.len(), 4);
            assert_eq!(after[0].id, "ticket-1");
            assert_eq!(after[0].title, "Printer offline renamed");
            assert_eq!(after[0].updated_at, 400);
            assert_eq!(after[1], rows[0]);
        })
    });
}

#[test]
fn ticket_detail_read_allowed_denied_missing_and_reread() {
    with_database(|pool| {
        Box::pin(async move {
            setup(&pool).await;
            let detail = ticket_detail(&pool, agent(), "ticket-1").await.unwrap().unwrap();
            assert_eq!(detail["id"], "ticket-1");
            assert_eq!(detail["title"], "Printer offline");
            assert_eq!(detail["owner_name"], "Agent Person");
            assert_eq!(detail["owner_eligible"], 1);
            assert_eq!(detail["reviewer_count"], 1);
            assert_eq!(detail["order_number"], Value::Null);
            assert_eq!(detail["customer_name"], Value::Null);
            let ordered = ticket_detail(&pool, agent(), "ticket-order")
                .await
                .unwrap()
                .unwrap();
            assert_eq!(ordered["order_number"], "SO-1");
            assert_eq!(ordered["customer_name"], "Support Customer");
            assert_eq!(ordered["owner_eligible"], 1);
            let reread = ticket_detail(&pool, agent(), "ticket-1").await.unwrap();
            assert_eq!(reread.as_ref().unwrap(), &detail);
            assert!(
                ticket_detail(&pool, agent(), "ticket-missing")
                    .await
                    .unwrap()
                    .is_none()
            );
            assert!(
                ticket_detail(&pool, agent(), "ticket-foreign")
                    .await
                    .unwrap()
                    .is_none()
            );
            assert!(
                ticket_detail(&pool, foreign(), "ticket-1")
                    .await
                    .unwrap()
                    .is_none()
            );
            let foreign_detail = ticket_detail(&pool, foreign(), "ticket-foreign")
                .await
                .unwrap()
                .unwrap();
            assert_eq!(foreign_detail["title"], "Foreign ticket");
            assert!(
                ticket_detail(
                    &pool,
                    scope(
                        "company",
                        "manager",
                        "assign-agent",
                        "custom_support_agent",
                        None,
                        None,
                    ),
                    "ticket-1",
                )
                .await
                .unwrap()
                .is_none()
            );
            assert!(
                ticket_detail(
                    &pool,
                    scope(
                        "company",
                        "agent",
                        "assign-expired",
                        "custom_support_agent",
                        None,
                        None,
                    ),
                    "ticket-1",
                )
                .await
                .unwrap()
                .is_none()
            );
            assert!(
                ticket_detail(
                    &pool,
                    scope(
                        "company",
                        "agent",
                        "assign-branch",
                        "custom_support_agent",
                        Some("branch-two"),
                        None,
                    ),
                    "ticket-1",
                )
                .await
                .unwrap()
                .is_none()
            );
            let mut loose = pool.raw().acquire().await.unwrap();
            denied_persistence(
                read_ticket_detail(&mut loose, &agent(), "ticket-1").await,
                "SUPPORT_SERIALIZABLE_REQUIRED",
            );
            sqlx::query("UPDATE support_tickets SET title='Printer offline renamed' WHERE id='ticket-1'")
                .execute(pool.raw())
                .await
                .unwrap();
            let after = ticket_detail(&pool, agent(), "ticket-1")
                .await
                .unwrap()
                .unwrap();
            assert_eq!(after["title"], "Printer offline renamed");
            assert_eq!(after["owner_name"], "Agent Person");
            assert_eq!(after["owner_eligible"], 1);
            assert_eq!(after["reviewer_count"], 1);
        })
    });
}

#[test]
fn incident_workspace_read_allowed_denied_missing_and_reread() {
    with_database(|pool| {
        Box::pin(async move {
            setup(&pool).await;
            let rows = incident_rows(&pool, agent()).await.unwrap();
            assert_eq!(
                rows.iter()
                    .map(|row| row["id"].as_str().unwrap())
                    .collect::<Vec<_>>(),
                vec!["incident-2", "incident-1"]
            );
            assert_eq!(rows[1]["title"], "Shared printer outage");
            assert_eq!(rows[1]["severity"], "normal");
            assert_eq!(rows[1]["status"], "open");
            assert_eq!(rows[1]["owner_id"], "manager");
            let reread = incident_rows(&pool, agent()).await.unwrap();
            assert_eq!(reread, rows);
            let branched = incident_rows(
                &pool,
                scope(
                    "company",
                    "agent",
                    "assign-branch",
                    "custom_support_agent",
                    Some("branch"),
                    None,
                ),
            )
            .await
            .unwrap();
            assert_eq!(branched.len(), 1);
            assert_eq!(branched[0]["id"], "incident-1");
            let foreign_rows = incident_rows(&pool, foreign()).await.unwrap();
            assert_eq!(foreign_rows.len(), 1);
            assert_eq!(foreign_rows[0]["id"], "incident-foreign");
            assert_eq!(foreign_rows[0]["title"], "Foreign incident");
            assert!(
                incident_rows(
                    &pool,
                    scope("ghost", "agent", "assign-agent", "custom_support_agent", None, None),
                )
                .await
                .unwrap()
                .is_empty()
            );
            assert!(
                incident_rows(
                    &pool,
                    scope(
                        "company",
                        "manager",
                        "assign-agent",
                        "custom_support_agent",
                        None,
                        None,
                    ),
                )
                .await
                .unwrap()
                .is_empty()
            );
            assert!(
                incident_rows(
                    &pool,
                    scope(
                        "company",
                        "agent",
                        "assign-expired",
                        "custom_support_agent",
                        None,
                        None,
                    ),
                )
                .await
                .unwrap()
                .is_empty()
            );
            let mut loose = pool.raw().acquire().await.unwrap();
            denied_persistence(
                read_incident_workspace(&mut loose, &agent()).await,
                "SUPPORT_SERIALIZABLE_REQUIRED",
            );
            sqlx::query(
                "UPDATE support_incidents SET title='Shared printer outage renamed' WHERE id='incident-1'",
            )
            .execute(pool.raw())
            .await
            .unwrap();
            let after = incident_rows(&pool, agent()).await.unwrap();
            assert_eq!(after.len(), 2);
            assert_eq!(after[0], rows[0]);
            assert_eq!(after[1]["title"], "Shared printer outage renamed");
            assert_eq!(after[1]["owner_id"], "manager");
        })
    });
}

#[test]
fn incident_detail_read_allowed_denied_missing_and_reread() {
    with_database(|pool| {
        Box::pin(async move {
            setup(&pool).await;
            let detail = incident_detail(&pool, agent(), "incident-1")
                .await
                .unwrap()
                .unwrap();
            assert_eq!(detail["id"], "incident-1");
            assert_eq!(detail["title"], "Shared printer outage");
            assert_eq!(detail["owner_eligible"], 1);
            assert_eq!(detail["reviewer_eligible"], 0);
            assert_eq!(detail["reviewer_count"], 0);
            let reread = incident_detail(&pool, agent(), "incident-1").await.unwrap();
            assert_eq!(reread.as_ref().unwrap(), &detail);
            assert!(
                incident_detail(&pool, agent(), "incident-missing")
                    .await
                    .unwrap()
                    .is_none()
            );
            assert!(
                incident_detail(&pool, agent(), "incident-foreign")
                    .await
                    .unwrap()
                    .is_none()
            );
            assert!(
                incident_detail(&pool, foreign(), "incident-1")
                    .await
                    .unwrap()
                    .is_none()
            );
            let foreign_detail = incident_detail(&pool, foreign(), "incident-foreign")
                .await
                .unwrap()
                .unwrap();
            assert_eq!(foreign_detail["title"], "Foreign incident");
            assert!(
                incident_detail(
                    &pool,
                    scope(
                        "company",
                        "manager",
                        "assign-agent",
                        "custom_support_agent",
                        None,
                        None,
                    ),
                    "incident-1",
                )
                .await
                .unwrap()
                .is_none()
            );
            assert!(
                incident_detail(
                    &pool,
                    scope(
                        "company",
                        "agent",
                        "assign-expired",
                        "custom_support_agent",
                        None,
                        None,
                    ),
                    "incident-1",
                )
                .await
                .unwrap()
                .is_none()
            );
            let mut loose = pool.raw().acquire().await.unwrap();
            denied_persistence(
                read_incident_detail(&mut loose, &agent(), "incident-1").await,
                "SUPPORT_SERIALIZABLE_REQUIRED",
            );
            sqlx::query(
                "UPDATE support_incidents SET impact='Several cases share the same printer today' WHERE id='incident-1'",
            )
            .execute(pool.raw())
            .await
            .unwrap();
            let after = incident_detail(&pool, agent(), "incident-1")
                .await
                .unwrap()
                .unwrap();
            assert_eq!(after["impact"], "Several cases share the same printer today");
            assert_eq!(after["title"], "Shared printer outage");
            assert_eq!(after["owner_eligible"], 1);
            assert_eq!(after["reviewer_count"], 0);
        })
    });
}

#[test]
fn session_workspace_read_allowed_denied_missing_and_reread() {
    with_database(|pool| {
        Box::pin(async move {
            setup(&pool).await;
            let rows = session_rows(&pool, agent()).await.unwrap();
            assert_eq!(rows.len(), 1);
            assert_eq!(rows[0]["id"], "session-1");
            assert_eq!(rows[0]["status"], "pending");
            assert_eq!(rows[0]["requested_for"], "agent");
            assert_eq!(rows[0]["title"], "Order case");
            assert_eq!(rows[0]["order_number"], "SO-1");
            assert_eq!(rows[0]["customer_name"], "Support Customer");
            assert_eq!(rows[0]["requested_for_name"], "Agent Person");
            assert_eq!(rows[0]["can_review"], 0);
            assert_eq!(rows[0]["target_eligible"], 1);
            let reread = session_rows(&pool, agent()).await.unwrap();
            assert_eq!(reread, rows);
            let managed = session_rows(&pool, manager()).await.unwrap();
            assert_eq!(managed.len(), 1);
            assert_eq!(managed[0]["id"], "session-1");
            assert_eq!(managed[0]["can_review"], 1);
            let foreign_rows = session_rows(&pool, foreign()).await.unwrap();
            assert_eq!(foreign_rows.len(), 1);
            assert_eq!(foreign_rows[0]["id"], "session-foreign");
            assert_eq!(foreign_rows[0]["order_number"], "SO-F");
            assert!(
                session_rows(
                    &pool,
                    scope(
                        "company",
                        "foreign-agent",
                        "assign-foreign",
                        "custom_support_agent",
                        None,
                        None,
                    ),
                )
                .await
                .unwrap()
                .is_empty()
            );
            assert!(
                session_rows(
                    &pool,
                    scope("ghost", "agent", "assign-agent", "custom_support_agent", None, None),
                )
                .await
                .unwrap()
                .is_empty()
            );
            let mut loose = pool.raw().acquire().await.unwrap();
            denied_persistence(
                read_session_workspace(&mut loose, &agent()).await,
                "SUPPORT_SERIALIZABLE_REQUIRED",
            );
            sqlx::query("UPDATE support_sessions SET reason='Updated customer context' WHERE id='session-1'")
                .execute(pool.raw())
                .await
                .unwrap();
            let after = session_rows(&pool, agent()).await.unwrap();
            assert_eq!(after.len(), 1);
            assert_eq!(after[0]["reason"], "Updated customer context");
            assert_eq!(after[0]["status"], "pending");
            assert_eq!(after[0]["requested_for"], "agent");
        })
    });
}

#[test]
fn sla_read_allowed_denied_missing_and_reread() {
    with_database(|pool| {
        Box::pin(async move {
            setup(&pool).await;
            let policies = sla_policy_rows(&pool, "company", "manager").await.unwrap();
            assert_eq!(policies.len(), 1);
            assert_eq!(policies[0].id, "policy-1");
            assert_eq!(policies[0].name, "Working time");
            assert_eq!(policies[0].status, "approved");
            assert_eq!(policies[0].version, 1);
            assert_eq!(policies[0].created_by, "agent");
            assert_eq!(policies[0].actor_eligible, 1);
            let reread = sla_policy_rows(&pool, "company", "manager").await.unwrap();
            assert_eq!(reread, policies);
            let agent_policies = sla_policy_rows(&pool, "company", "agent").await.unwrap();
            assert_eq!(agent_policies.len(), 1);
            assert_eq!(agent_policies[0].actor_eligible, 0);
            let foreign_policies =
                sla_policy_rows(&pool, "foreign", "foreign-agent").await.unwrap();
            assert_eq!(foreign_policies.len(), 1);
            assert_eq!(foreign_policies[0].id, "policy-foreign");
            assert_eq!(foreign_policies[0].actor_eligible, 0);
            assert!(sla_policy_rows(&pool, "ghost", "agent")
                .await
                .unwrap()
                .is_empty());
            let tickets = sla_ticket_rows(&pool, agent()).await.unwrap();
            assert_eq!(tickets.len(), 1);
            assert_eq!(tickets[0].id, "ticket-sla");
            assert_eq!(tickets[0].title, "Clock case");
            assert_eq!(tickets[0].sla_policy_id.as_deref(), Some("policy-1"));
            assert_eq!(tickets[0].sla_policy_version, Some(1));
            let foreign_tickets = sla_ticket_rows(&pool, foreign()).await.unwrap();
            assert_eq!(foreign_tickets.len(), 1);
            assert_eq!(foreign_tickets[0].id, "ticket-sla-foreign");
            assert_eq!(
                foreign_tickets[0].sla_policy_id.as_deref(),
                Some("policy-foreign")
            );
            let alerts = sla_alert_rows(&pool, agent()).await.unwrap();
            assert_eq!(alerts.len(), 1);
            assert_eq!(alerts[0]["id"], "alert-1");
            assert_eq!(alerts[0]["title"], "Clock case");
            assert_eq!(alerts[0]["can_ack"], 0);
            assert_eq!(alerts[0]["recipients"], 1);
            let foreign_alerts = sla_alert_rows(&pool, foreign()).await.unwrap();
            assert_eq!(foreign_alerts.len(), 1);
            assert_eq!(foreign_alerts[0]["id"], "alert-foreign");
            let mut loose = pool.raw().acquire().await.unwrap();
            denied_persistence(
                read_sla_policy_records(
                    &mut loose,
                    &CompanyId::new("company").unwrap(),
                    "manager",
                )
                .await,
                "SUPPORT_SERIALIZABLE_REQUIRED",
            );
            sqlx::query("INSERT INTO support_sla_policies(id,company_id,name,policy_json,status,version,created_by,approved_by,approved_at,created_at,updated_at)VALUES('policy-2','company','Draft resolution','{\"calendar\":{\"timezone\":\"Asia/Bangkok\",\"weekdays\":[1,2,3,4,5],\"opensAtMinute\":540,\"closesAtMinute\":1020,\"holidays\":[]},\"targetMinutes\":60,\"pauseWhileWaiting\":true}','draft',1,'agent',NULL,NULL,10,10)")
                .execute(pool.raw())
                .await
                .unwrap();
            let after = sla_policy_rows(&pool, "company", "manager").await.unwrap();
            assert_eq!(after.len(), 2);
            assert_eq!(after[0].id, "policy-2");
            assert_eq!(after[0].status, "draft");
            assert_eq!(after[1], policies[0]);
            let tickets_after = sla_ticket_rows(&pool, agent()).await.unwrap();
            assert_eq!(tickets_after, tickets);
        })
    });
}
