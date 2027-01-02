//! Native Billing workspace read and cost-review commands on migrated
//! PostgreSQL. These tests prove owner SQL, Holding isolation, exact account
//! CAS, command idempotency, audit/receipt persistence, rollback and committed
//! readback. They do not prove a Next/browser journey or composition mounting.
use erpx_billing_server::public::admin_command::{
    PgBillingAdminCommand, RevisePlan, execute_revise_plan,
};
use erpx_billing_server::public::cost::{
    BillingCostCommand, CompleteCostReview, DeleteCost, PgBillingCostCommand, RecordCost,
    execute_cost_command,
};
use erpx_billing_server::public::forecast_read::{
    billing_month, next_billing_month, read_seat_forecast_baseline, target_holding,
};
use erpx_billing_server::public::target_assignment::read_target_assignment;
use erpx_billing_server::public::target::PgTargetBillingRepository;
use erpx_billing_server::public::target_rate_command::execute_rate_target_with;
use erpx_billing_server::public::workspace::{BillingActor, PgBillingWorkspace, billing_workspace};
use erpx_platform_runtime_server::public::postgres::{
    DatabaseConfig, DatabasePool, MigrationTrack, PgTransactionError, PgUnitOfWork, PoolLimits,
    TransactionOptions, connect_pool, load_migrations, migrate_database,
};
use erpx_platform_shared_server::public::{
    AssignmentId, BusinessError, CommandKey, HoldingId, RecordId, TimestampMillis, UserId,
};
use sqlx::{AssertSqlSafe, Connection, PgConnection, Row, postgres::PgConnectOptions};
use std::{
    str::FromStr,
    sync::atomic::{AtomicU64, Ordering},
    time::Duration,
};

static NEXT_DATABASE: AtomicU64 = AtomicU64::new(0);

const NOW: TimestampMillis = TimestampMillis::new(1_800_000_000_000);
const PERIOD_START: i64 = 1_778_000_000_000;
const PERIOD_END: i64 = 1_780_000_000_000;

fn business(error: PgTransactionError<BusinessError>) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        other => panic!("expected an owner business failure, got {other:?}"),
    }
}

fn target() -> HoldingId {
    HoldingId::new("h001").unwrap()
}

fn actor() -> BillingActor {
    BillingActor {
        user_id: UserId::new("admin").unwrap(),
        assignment_id: AssignmentId::new("assignment").unwrap(),
        holding_id: None,
        platform: true,
        role: "platform_admin".into(),
        expires_at: None,
    }
}

fn key(value: &str) -> CommandKey {
    CommandKey::new(value).unwrap()
}

async fn run_assign(
    pool: &DatabasePool,
    actor: &BillingActor,
    target: &HoldingId,
    command: &erpx_billing_server::public::target_command::AssignTarget,
    now: TimestampMillis,
) -> Result<erpx_billing_server::public::cost::CommandReceipt, PgTransactionError<BusinessError>> {
    let pool = pool.clone();
    let actor = actor.clone();
    let target = target.clone();
    let command = command.clone();
    PgUnitOfWork::new(pool)
        .run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
            let actor = actor.clone();
            let target = target.clone();
            let command = command.clone();
            Box::pin(async move {
                erpx_billing_server::public::target_command::assign_target(
                    connection, &actor, &target, &command, now,
                )
                .await
            })
        })
        .await
}

async fn run_evidence(
    pool: &DatabasePool,
    actor: &BillingActor,
    target: &HoldingId,
    command: &erpx_billing_server::public::target_evidence_command::BillingTargetEvidenceCommand,
    now: TimestampMillis,
) -> Result<erpx_billing_server::public::cost::CommandReceipt, PgTransactionError<BusinessError>> {
    run_evidence_with_storage(pool, actor, target, command, now, 20_000_000_000).await
}

async fn run_evidence_with_storage(
    pool: &DatabasePool,
    actor: &BillingActor,
    target: &HoldingId,
    command: &erpx_billing_server::public::target_evidence_command::BillingTargetEvidenceCommand,
    now: TimestampMillis,
    storage_limit: i64,
) -> Result<erpx_billing_server::public::cost::CommandReceipt, PgTransactionError<BusinessError>> {
    let pool = pool.clone();
    let actor = actor.clone();
    let target = target.clone();
    let command = command.clone();
    PgUnitOfWork::new(pool)
        .run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
            let actor = actor.clone();
            let target = target.clone();
            let command = command.clone();
            Box::pin(async move {
                erpx_billing_server::public::target_evidence_command::execute_target_evidence(
                    connection,
                    &actor,
                    &target,
                    &command,
                    now,
                    storage_limit,
                )
                .await
            })
        })
        .await
}

async fn run_provider(
    pool: &DatabasePool,
    actor: &BillingActor,
    target: &HoldingId,
    command: &erpx_billing_server::public::target_provider_command::BillingTargetProviderCommand,
    now: TimestampMillis,
) -> Result<erpx_billing_server::public::cost::CommandReceipt, PgTransactionError<BusinessError>> {
    let pool = pool.clone();
    let actor = actor.clone();
    let target = target.clone();
    let command = command.clone();
    PgUnitOfWork::new(pool)
        .run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
            let actor = actor.clone();
            let target = target.clone();
            let command = command.clone();
            Box::pin(async move {
                erpx_billing_server::public::target_provider_command::execute_target_provider(
                    connection, &actor, &target, &command, now,
                )
                .await
            })
        })
        .await
}

async fn run_rate(
    pool: &DatabasePool,
    actor: &BillingActor,
    target: &HoldingId,
    command: &erpx_billing_server::public::target_rate_command::RateTarget,
    now: TimestampMillis,
) -> Result<erpx_billing_server::public::cost::CommandReceipt, PgTransactionError<BusinessError>> {
    let pool = pool.clone();
    let actor = actor.clone();
    let target = target.clone();
    let command = command.clone();
    PgUnitOfWork::new(pool)
        .run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
            let actor = actor.clone();
            let target = target.clone();
            let command = command.clone();
            Box::pin(async move {
                erpx_billing_server::public::target_rate_command::execute_rate_target(
                    connection, &actor, &target, &command, now,
                )
                .await
            })
        })
        .await
}

async fn run_rate_administrator(
    pool: &DatabasePool,
    actor: &BillingActor,
    target: &HoldingId,
    command: &erpx_billing_server::public::target_rate_command::RateTarget,
    now: TimestampMillis,
) -> Result<erpx_billing_server::public::cost::CommandReceipt, PgTransactionError<BusinessError>> {
    let pool = pool.clone();
    let actor = actor.clone();
    let target = target.clone();
    let command = command.clone();
    PgUnitOfWork::new(pool)
        .run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
            let actor = actor.clone();
            let target = target.clone();
            let command = command.clone();
            Box::pin(async move {
                const PLATFORM_ENTITLEMENT_SQL: &str = "WITH server_now AS \
                 (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint AS now_ms) \
                 SELECT EXISTS(SELECT 1 FROM platform_assignments a CROSS JOIN server_now n \
                 WHERE a.id=$1 AND a.user_id=$2 AND a.role=$3 AND a.revoked_at IS NULL \
                 AND a.valid_from<=n.now_ms AND a.valid_until>n.now_ms \
                 AND iam_assignment_active(a.id,n.now_ms) \
                 AND iam_principal_active(a.user_id,'platform',n.now_ms) \
                 AND ($4::bigint IS NULL OR $4::bigint>n.now_ms))";
                const HOLDING_ENTITLEMENT_SQL: &str = "WITH server_now AS \
                 (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint AS now_ms) \
                 SELECT EXISTS(SELECT 1 FROM holding_bindings b CROSS JOIN server_now n \
                 WHERE b.holding_id=$1 AND b.status='active' \
                 AND ($2::bigint IS NULL OR $2::bigint>n.now_ms))";
                let entitled = if actor.platform {
                    actor.role == "platform_admin"
                        && (actor.holding_id.is_none()
                            || actor.holding_id.as_ref() == Some(&target))
                        && sqlx::query_scalar::<_, bool>(PLATFORM_ENTITLEMENT_SQL)
                            .bind(actor.assignment_id.as_str())
                            .bind(actor.user_id.as_str())
                            .bind(actor.role.as_str())
                            .bind(actor.expires_at)
                            .fetch_one(&mut *connection)
                            .await
                            .expect("platform entitlement fact read failed")
                } else {
                    actor.role == "holding_owner"
                        && actor.holding_id.as_ref() == Some(&target)
                        && sqlx::query_scalar::<_, bool>(HOLDING_ENTITLEMENT_SQL)
                            .bind(target.as_str())
                            .bind(actor.expires_at)
                            .fetch_one(&mut *connection)
                            .await
                            .expect("holding entitlement fact read failed")
                };
                let proof = PgTargetBillingRepository::license_proof(
                    actor.user_id.clone(),
                    actor.assignment_id.clone(),
                    target.clone(),
                    entitled,
                );
                let mut repository =
                    PgTargetBillingRepository::new_with_license_proof(connection, proof);
                execute_rate_target_with(&actor, &target, &command, &mut repository, now).await
            })
        })
        .await
}

async fn run_revise(
    pool: &DatabasePool,
    actor: &BillingActor,
    target: &HoldingId,
    command: &RevisePlan,
    now: TimestampMillis,
) -> Result<erpx_billing_server::public::cost::CommandReceipt, PgTransactionError<BusinessError>> {
    let pool = pool.clone();
    let actor = actor.clone();
    let target = target.clone();
    let command = command.clone();
    PgUnitOfWork::new(pool)
        .run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
            let actor = actor.clone();
            let target = target.clone();
            let command = command.clone();
            Box::pin(async move {
                let mut repository = PgBillingAdminCommand::new(connection);
                execute_revise_plan(&actor, &target, &command, &mut repository, now).await
            })
        })
        .await
}

fn revise_plan(key_value: &str, plan_revision: i64) -> RevisePlan {
    RevisePlan {
        key: key(key_value),
        expected_version: 4,
        reason: "Revised support price".into(),
        plan_id: Some("standard".into()),
        support_satang: Some(51_000),
        plan_revision: Some(plan_revision),
    }
}

fn record(key_value: &str, version: i64) -> BillingCostCommand {
    BillingCostCommand::Record(RecordCost {
        key: key(key_value),
        expected_version: version,
        reason: "Reviewed actual cost".into(),
        period_id: RecordId::new("period-10").unwrap(),
        cost_id: None,
        category: "hosting".into(),
        amount_satang: 12_500,
        service_start: PERIOD_START,
        service_end: PERIOD_END,
        note: "  Provider hosting  ".into(),
        simulated: false,
        evidence_id: Some(RecordId::new("evidence-1").unwrap()),
        original_invoice_id: None,
    })
}

async fn migrate(pool: &DatabasePool) {
    let root =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../migrations/postgres");
    let files = load_migrations(root, MigrationTrack::Control)
        .await
        .unwrap();
    migrate_database(pool, MigrationTrack::Control, &files)
        .await
        .unwrap();
}

async fn setup(pool: &DatabasePool) {
    migrate(pool).await;
    sqlx::raw_sql(
        "INSERT INTO holding_bindings\
         (holding_id,slug,display_name,write_binding,read_binding,files_binding,status) VALUES \
         ('h001','acme','Acme','write-h001','read-h001','files-h001','active'),\
         ('h002','northstar','Northstar','write-h002','read-h002','files-h002','active');\
         INSERT INTO billing_accounts(holding_id,version,customer_id,payment_mode,created_at) VALUES \
         ('h001',4,'customer-1','manual',100),\
         ('h002',1,'customer-2','manual',100);\
         INSERT INTO billing_enrollments(id,holding_id,plan_id,started_at) VALUES \
         ('enrollment-1','h001','standard',1770000000000),\
         ('enrollment-2','h002','standard',1770000000000);\
         INSERT INTO billing_periods\
         (id,holding_id,enrollment_id,month,start_at,end_at,plan_id,plan_revision,support_satang,costs_complete) VALUES \
         ('period-10','h001','enrollment-1','2026-10',1778000000000,1780000000000,'standard',1,50000,true),\
         ('period-foreign','h002','enrollment-2','2026-10',1778000000000,1780000000000,'standard',1,50000,true);\
         INSERT INTO billing_costs\
         (id,holding_id,period_id,category,amount_satang,service_start,service_end,note,simulated,evidence_id,created_at) VALUES \
         ('cost-1','h001','period-10','hosting',12500,1778000000000,1780000000000,'Provider hosting',false,'evidence-1',500),\
         ('cost-foreign','h002','period-foreign','hosting',9900,1778000000000,1780000000000,'Foreign hosting',false,NULL,500);\
         INSERT INTO billing_invoices\
         (id,holding_id,period_id,kind,status,total_satang,lines_json,payment_mode,created_at,approved_by,updated_at) VALUES \
         ('invoice-1','h001','period-10','main','open',62500,'[{\"description\":\"Hosting\",\"amount\":12500,\"start\":1778000000000,\"end\":1780000000000}]','manual',600,'admin',600),\
         ('invoice-foreign','h002','period-foreign','main','open',50000,'[]','manual',600,'admin',600);\
         INSERT INTO billing_audit(id,holding_id,actor,action,reason,details_json,created_at) VALUES \
         ('audit-1','h001','admin','cost','Reviewed actual cost','{}',600),\
         ('audit-foreign','h002','admin','cost','Foreign cost','{}',600);\
         INSERT INTO billing_jobs(id,holding_id,invoice_id,kind,next_at,created_at) VALUES \
         ('job-1','h001','invoice-1','manual',700,700),\
         ('job-foreign','h002','invoice-foreign','manual',700,700);\
         INSERT INTO beta_billing(holding_id,customer_id,status,last_event_at,updated_at) VALUES \
         ('h001','customer-1','active',600,600),\
         ('h002','customer-2','active',600,600);\
         INSERT INTO stripe_inbox(id,event_type,created_at,state,payload_json,last_error) VALUES \
         ('inbox-1','invoice.payment_failed',600,'pending','{\"data\":{\"object\":{\"customer\":\"customer-1\"}}}','provider retry'),\
         ('inbox-foreign','invoice.payment_failed',600,'pending','{\"data\":{\"object\":{\"customer\":\"customer-2\"}}}','foreign retry');\
         INSERT INTO billing_evidence\
         (id,holding_id,filename,mime,size,sha256,actor,created_at,object_key,detected_mime,source_state,scanned_at,scanner_definition_at) VALUES \
         ('evidence-1','h001','provider.pdf','application/pdf',3,'aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa','admin',500,'h001/evidence-1','application/pdf','available',500,500),\
         ('evidence-foreign','h002','foreign.pdf','application/pdf',3,'bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb','admin',500,'h002/evidence-foreign','application/pdf','available',500,500);",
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

fn with_database<F, Fut>(test: F)
where
    F: FnOnce(DatabasePool) -> Fut,
    Fut: std::future::Future<Output = ()> + Send + 'static,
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
        let token = format!(
            "{}{}{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos(),
            NEXT_DATABASE.fetch_add(1, Ordering::Relaxed)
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
        let outcome = tokio::spawn(test(pool.clone())).await;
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
        if let Err(error) = outcome {
            if error.is_panic() {
                std::panic::resume_unwind(error.into_panic());
            }
            panic!("billing database test cancelled");
        }
    });
}

async fn read(pool: &DatabasePool, actor: BillingActor) -> Result<(), BusinessError> {
    PgUnitOfWork::new(pool.clone())
        .run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
            let actor = actor.clone();
            Box::pin(async move {
                let mut repository = PgBillingWorkspace::new(connection);
                billing_workspace(&actor, &target(), &mut repository, NOW)
                    .await
                    .map(|_| ())
            })
        })
        .await
        .map_err(business)
}

#[test]
fn workspace_reads_only_the_current_holding_and_fails_closed_on_foreign_or_missing_actor_scope() {
    with_database(|pool| async move {
        setup(&pool).await;
        PgUnitOfWork::new(pool.clone())
            .run::<_, BusinessError, _>(TransactionOptions::default(), |connection| {
                Box::pin(async move {
                    let mut repository = PgBillingWorkspace::new(connection);
                    let workspace = billing_workspace(&actor(), &target(), &mut repository, NOW)
                        .await
                        .unwrap();
                    assert_eq!(workspace.account.as_ref().unwrap().holding_id, "h001");
                    assert_eq!(workspace.periods.len(), 1);
                    assert_eq!(workspace.periods[0].id, "period-10");
                    assert_eq!(workspace.costs.len(), 1);
                    assert_eq!(workspace.costs[0].id, "cost-1");
                    assert_eq!(workspace.invoices.len(), 1);
                    assert_eq!(workspace.audit[0].id, "audit-1");
                    assert_eq!(workspace.jobs[0].id, "job-1");
                    assert_eq!(workspace.legacy.as_ref().unwrap().subscription_id, None);
                    Ok(())
                })
            })
            .await
            .unwrap();

        let mut owner = actor();
        owner.platform = false;
        owner.role = "holding_owner".into();
        owner.holding_id = Some(target());
        assert!(read(&pool, owner).await.is_ok());

        let mut foreign = actor();
        foreign.platform = false;
        foreign.role = "holding_owner".into();
        foreign.holding_id = Some(HoldingId::new("h002").unwrap());
        assert_eq!(read(&pool, foreign).await.unwrap_err().code, "FORBIDDEN");
    });
}

#[test]
fn record_replay_complete_and_delete_persist_cost_audit_receipt_and_versions() {
    with_database(|pool| async move {
        setup(&pool).await;
        let command = record("billing-command-0001", 4);
        let receipt = PgUnitOfWork::new(pool.clone())
            .run::<_, BusinessError, _>(TransactionOptions::default(), |connection| {
                let command = command.clone();
                Box::pin(async move {
                    let mut repository = PgBillingCostCommand::new(connection);
                    execute_cost_command(&actor(), &target(), &command, &mut repository, NOW).await
                })
            })
            .await
            .unwrap();
        assert_eq!(receipt.result_json, "{\"ok\":true}");
        assert_eq!(
            count(&pool, "billing_accounts", "holding_id='h001' AND version=5").await,
            1
        );
        assert_eq!(
            count(
                &pool,
                "billing_costs",
                "id='billing-cost-billing-command-0001' AND holding_id='h001' AND note='Provider hosting'"
            )
            .await,
            1
        );
        assert_eq!(
            count(
                &pool,
                "billing_periods",
                "id='period-10' AND costs_complete=FALSE"
            )
            .await,
            1
        );
        assert_eq!(
            count(
                &pool,
                "billing_audit",
                "action='cost' AND holding_id='h001'"
            )
            .await,
            2
        );
        assert_eq!(
            count(&pool, "billing_receipts", "id='billing-command-0001'").await,
            1
        );

        let replay = PgUnitOfWork::new(pool.clone())
            .run::<_, BusinessError, _>(TransactionOptions::default(), |connection| {
                let command = command.clone();
                Box::pin(async move {
                    let mut repository = PgBillingCostCommand::new(connection);
                    execute_cost_command(&actor(), &target(), &command, &mut repository, NOW).await
                })
            })
            .await
            .unwrap();
        assert_eq!(replay.result_json, receipt.result_json);
        assert_eq!(
            count(
                &pool,
                "billing_audit",
                "action='cost' AND holding_id='h001'"
            )
            .await,
            2
        );
        assert_eq!(count(&pool, "billing_costs", "holding_id='h001'").await, 2);

        let mut changed = record("billing-command-0001", 5);
        if let BillingCostCommand::Record(record) = &mut changed {
            record.note = "Changed after replay".into();
        }
        let error = PgUnitOfWork::new(pool.clone())
            .run::<_, BusinessError, _>(TransactionOptions::default(), |connection| {
                let changed = changed.clone();
                Box::pin(async move {
                    let mut repository = PgBillingCostCommand::new(connection);
                    execute_cost_command(&actor(), &target(), &changed, &mut repository, NOW).await
                })
            })
            .await
            .unwrap_err();
        assert_eq!(business(error).code, "KEY_CONFLICT");

        let complete = BillingCostCommand::Complete(CompleteCostReview {
            key: key("billing-complete-0001"),
            expected_version: 5,
            reason: "Reviewed the whole month".into(),
            period_id: RecordId::new("period-10").unwrap(),
            complete: true,
        });
        PgUnitOfWork::new(pool.clone())
            .run::<_, BusinessError, _>(TransactionOptions::default(), |connection| {
                let complete = complete.clone();
                Box::pin(async move {
                    let mut repository = PgBillingCostCommand::new(connection);
                    execute_cost_command(&actor(), &target(), &complete, &mut repository, NOW).await
                })
            })
            .await
            .unwrap();
        assert_eq!(
            count(
                &pool,
                "billing_periods",
                "id='period-10' AND costs_complete=TRUE"
            )
            .await,
            1
        );
        assert_eq!(
            count(&pool, "billing_accounts", "holding_id='h001' AND version=6").await,
            1
        );

        let delete = BillingCostCommand::Delete(DeleteCost {
            key: key("billing-delete-0001"),
            expected_version: 6,
            reason: "Remove incorrect cost".into(),
            cost_id: RecordId::new("cost-1").unwrap(),
        });
        PgUnitOfWork::new(pool.clone())
            .run::<_, BusinessError, _>(TransactionOptions::default(), |connection| {
                let delete = delete.clone();
                Box::pin(async move {
                    let mut repository = PgBillingCostCommand::new(connection);
                    execute_cost_command(&actor(), &target(), &delete, &mut repository, NOW).await
                })
            })
            .await
            .unwrap();
        assert_eq!(count(&pool, "billing_costs", "id='cost-1'").await, 0);
        assert_eq!(
            count(
                &pool,
                "billing_periods",
                "id='period-10' AND costs_complete=FALSE"
            )
            .await,
            1
        );
        assert_eq!(
            count(&pool, "billing_accounts", "holding_id='h001' AND version=7").await,
            1
        );
    });
}

#[test]
fn negative_commands_fail_before_writing_and_a_late_audit_failure_rolls_back() {
    with_database(|pool| async move {
        setup(&pool).await;
        let stale = PgUnitOfWork::new(pool.clone())
            .run::<_, BusinessError, _>(TransactionOptions::default(), |connection| {
                let command = record("billing-stale-0001", 3);
                Box::pin(async move {
                    let mut repository = PgBillingCostCommand::new(connection);
                    execute_cost_command(&actor(), &target(), &command, &mut repository, NOW).await
                })
            })
            .await
            .unwrap_err();
        assert_eq!(business(stale).code, "VERSION_CONFLICT");
        assert_eq!(count(&pool, "billing_costs", "holding_id='h001'").await, 1);

        let mut missing_evidence = record("billing-evidence-0001", 4);
        if let BillingCostCommand::Record(record) = &mut missing_evidence {
            record.evidence_id = None;
        }
        let error = PgUnitOfWork::new(pool.clone())
            .run::<_, BusinessError, _>(TransactionOptions::default(), |connection| {
                let command = missing_evidence.clone();
                Box::pin(async move {
                    let mut repository = PgBillingCostCommand::new(connection);
                    execute_cost_command(&actor(), &target(), &command, &mut repository, NOW).await
                })
            })
            .await
            .unwrap_err();
        assert_eq!(business(error).code, "EVIDENCE_REQUIRED");

        let mut foreign_evidence = record("billing-foreign-evidence-0001", 4);
        if let BillingCostCommand::Record(record) = &mut foreign_evidence {
            record.evidence_id = Some(RecordId::new("evidence-foreign").unwrap());
        }
        let error = PgUnitOfWork::new(pool.clone())
            .run::<_, BusinessError, _>(TransactionOptions::default(), |connection| {
                let command = foreign_evidence.clone();
                Box::pin(async move {
                    let mut repository = PgBillingCostCommand::new(connection);
                    execute_cost_command(&actor(), &target(), &command, &mut repository, NOW).await
                })
            })
            .await
            .unwrap_err();
        assert_eq!(business(error).code, "INVALID_EVIDENCE");

        let rollback_key = "billing-rollback-0001";
        sqlx::query(
            "INSERT INTO billing_audit(id,holding_id,actor,action,reason,details_json,created_at) \
             VALUES($1,'h001','admin','cost','Preexisting collision','{}',700)",
        )
        .bind(format!("billing-audit-{rollback_key}"))
        .execute(pool.raw())
        .await
        .unwrap();
        let error = PgUnitOfWork::new(pool.clone())
            .run::<_, BusinessError, _>(TransactionOptions::default(), |connection| {
                let command = record(rollback_key, 4);
                Box::pin(async move {
                    let mut repository = PgBillingCostCommand::new(connection);
                    execute_cost_command(&actor(), &target(), &command, &mut repository, NOW).await
                })
            })
            .await
            .unwrap_err();
        assert!(matches!(error, PgTransactionError::Persistence(_)));
        assert_eq!(
            count(
                &pool,
                "billing_costs",
                &format!("id='billing-cost-{rollback_key}'")
            )
            .await,
            0
        );
        assert_eq!(
            count(&pool, "billing_accounts", "holding_id='h001' AND version=4").await,
            1
        );
        assert_eq!(
            count(&pool, "billing_receipts", &format!("id='{rollback_key}'")).await,
            0
        );
        assert_eq!(
            count(
                &pool,
                "billing_periods",
                "id='period-10' AND costs_complete=TRUE"
            )
            .await,
            1
        );
    });
}

#[test]
fn transaction_and_serializable_guards_are_required_by_the_adapters() {
    with_database(|pool| async move {
        setup(&pool).await;
        let mut connection = pool.raw().acquire().await.unwrap();
        let mut repository = PgBillingWorkspace::new(&mut connection);
        let error = billing_workspace(&actor(), &target(), &mut repository, NOW)
            .await
            .unwrap_err();
        assert!(matches!(error, PgTransactionError::Persistence(_)));

        let mut transaction = connection.begin().await.unwrap();
        let mut repository = PgBillingWorkspace::new(&mut transaction);
        let error = billing_workspace(&actor(), &target(), &mut repository, NOW)
            .await
            .unwrap_err();
        assert!(matches!(error, PgTransactionError::Persistence(_)));
        transaction.rollback().await.unwrap();
        drop(connection);
    });
}

#[test]
fn forecast_baseline_reads_control_projection_and_preserves_wire_contract() {
    with_database(|pool| async move {
        migrate(&pool).await;
        sqlx::raw_sql(
            "INSERT INTO holding_bindings(holding_id,slug,display_name,write_binding,read_binding,files_binding,status) VALUES ('h001','acme','Acme','write-h001','read-h001','files-h001','active');             INSERT INTO billing_target_prices(id,effective_month,base_monthly_satang,included_original_bytes,storage_satang_per_gb_month,ai_markup_percent,created_at,created_by,seat_terms_status,included_seats,seat_monthly_satang,storage_allowance_mode,rating_enabled) VALUES             ('forecast-current-2026-10','2026-10',0,20000000000,500,10,0,'fixture','defined',0,49900,'per_paid_seat_time',TRUE),             ('forecast-future-2026-12','2026-12',0,20000000000,500,10,0,'fixture','defined',0,59900,'per_paid_seat_time',TRUE);             INSERT INTO billing_usage_snapshots(holding_id,month,snapshot_id,refreshed_at,source_count,storage_coverage,active_seat_count,active_seat_observed_at) VALUES ('h001','2026-09','snap-1',1234,2,'partial',282,1200);             INSERT INTO billing_usage_meters(holding_id,month,source_key,company_id,company_name,meter_kind,funding_source,pricing_status,quantity,active_at_period_end,snapshot_id) VALUES             ('h001','2026-09',repeat('a',64),'company','Acme','storage','erpx','unpriced',2636112,TRUE,'snap-1'),             ('h001','2026-09',repeat('b',64),'company','Acme','ai','erpx','unpriced',999,TRUE,'snap-1');",
        )
        .execute(pool.raw())
        .await
        .unwrap();
        let now = 1_789_430_400_000_i64;
        let holding = target_holding("h001").unwrap();
        let mut c = pool.raw().acquire().await.unwrap();
        let baseline = read_seat_forecast_baseline(&mut c, &holding, now)
            .await
            .unwrap();
        assert_eq!(
            baseline.to_wire().unwrap(),
            serde_json::json!({
                "generatedAt": now,
                "forecastMonth": "2026-10",
                "sourceMonth": "2026-09",
                "model": "seat_what_if",
                "price": {
                    "id": "forecast-current-2026-10",
                    "effectiveMonth": "2026-10",
                    "baseMonthlySatang": 0,
                    "includedOriginalBytes": 20_000_000_000_i64,
                    "storageSatangPerGbMonth": 500,
                    "aiMarkupPercent": 10,
                    "seatTermsStatus": "defined",
                    "includedSeats": 0,
                    "seatMonthlySatang": 49_900,
                    "storageAllowanceMode": "per_paid_seat_time",
                    "ratingEnabled": true
                },
                "priceEffectiveForMonth": true,
                "seats": { "count": 282, "observedAt": 1_200 },
                "storage": { "originalBytes": 2_636_112, "observedAt": 1_234, "coverage": "partial" }
            })
        );
        let created: (i64, i64) = sqlx::query_as(
            "SELECT (SELECT COUNT(*) FROM billing_target_assignments WHERE holding_id=$1),
                    (SELECT COUNT(*) FROM billing_target_rated_periods WHERE holding_id=$1)",
        )
        .bind(holding.as_str())
        .fetch_one(&mut *c)
        .await
        .unwrap();
        assert_eq!(created, (0, 0));
        // A source-count mismatch makes storage unavailable but keeps seats.
        sqlx::query("UPDATE billing_usage_snapshots SET source_count=3 WHERE holding_id='h001' AND month='2026-09'").execute(pool.raw()).await.unwrap();
        let mismatch = read_seat_forecast_baseline(&mut c, &holding, now)
            .await
            .unwrap();
        assert_eq!(mismatch.seats.count, Some(282));
        assert_eq!(mismatch.storage.original_bytes, None);
        assert_eq!(mismatch.storage.coverage, "unavailable");
    });
}

#[test]
fn forecast_months_match_javascript_bangkok_boundaries() {
    assert_eq!(billing_month(1_789_430_400_000).unwrap(), "2026-09");
    assert_eq!(next_billing_month(1_789_430_400_000).unwrap(), "2026-10");
    assert_eq!(billing_month(1_798_675_200_000).unwrap(), "2026-12");
    assert_eq!(next_billing_month(1_798_675_200_000).unwrap(), "2027-01");
    assert_eq!(billing_month(1_798_783_200_000).unwrap(), "2027-01");
    assert_eq!(target_holding("h003").unwrap_err().code, "HOLDING_REQUIRED");
    assert_eq!(target_holding("h001").unwrap().as_str(), "h001");
}

#[test]
fn forecast_future_price_null_seats_and_invalid_source_fail_closed() {
    with_database(|pool| async move {
        migrate(&pool).await;
        sqlx::raw_sql(
            "INSERT INTO holding_bindings(holding_id,slug,display_name,write_binding,read_binding,files_binding,status) VALUES ('h001','acme','Acme','write-h001','read-h001','files-h001','active');\
             INSERT INTO billing_usage_snapshots(holding_id,month,snapshot_id,refreshed_at,source_count,storage_coverage,active_seat_count,active_seat_observed_at) VALUES ('h001','2026-01','snap-null',1234,0,'partial',NULL,NULL);",
        )
        .execute(pool.raw())
        .await
        .unwrap();
        let holding = target_holding("h001").unwrap();
        let now = 1_768_435_200_000_i64;
        let mut c = pool.raw().acquire().await.unwrap();
        let baseline = read_seat_forecast_baseline(&mut c, &holding, now)
            .await
            .unwrap();
        assert_eq!(baseline.forecast_month, "2026-02");
        assert_eq!(
            baseline.price.as_ref().unwrap().id,
            "holding-usage-2026-12-v3"
        );
        assert!(!baseline.price_effective_for_month);
        assert_eq!(baseline.seats.count, None);
        assert_eq!(baseline.seats.observed_at, None);
        assert_eq!(baseline.storage.original_bytes, Some(0));
        sqlx::query(
            "INSERT INTO billing_target_prices(id,effective_month,base_monthly_satang,included_original_bytes,storage_satang_per_gb_month,ai_markup_percent,created_at,created_by,seat_terms_status,included_seats,seat_monthly_satang,storage_allowance_mode,rating_enabled) VALUES ('forecast-aaa-unsafe','2026-03',0,9007199254740993,0,10,0,'fixture','defined',0,49900,'per_paid_seat_time',TRUE)",
        )
        .execute(pool.raw())
        .await
        .unwrap();
        let error = read_seat_forecast_baseline(&mut c, &holding, now)
            .await
            .unwrap_err();
        assert_eq!(business(error).code, "BILLING_SOURCE_INVALID");
    });
}

#[test]
fn target_assignment_and_price_read_matches_actual_typescript_mapping() {
    with_database(|pool| async move {
        migrate(&pool).await;
        sqlx::raw_sql(
            "INSERT INTO holding_bindings(holding_id,slug,display_name,write_binding,read_binding,files_binding,status) VALUES ('h001','acme','Acme','write-h001','read-h001','files-h001','active');\
             INSERT INTO billing_target_prices(id,effective_month,base_monthly_satang,included_original_bytes,storage_satang_per_gb_month,ai_markup_percent,created_at,created_by,seat_terms_status,included_seats,seat_monthly_satang,storage_allowance_mode,rating_enabled) VALUES ('target-assign-price','2026-10',0,20000000000,500,10,0,'fixture','defined',0,49900,'per_paid_seat_time',TRUE);\
             INSERT INTO billing_target_assignments(holding_id,effective_month,price_id,mode,service_started_at,assigned_by,reason,created_at) VALUES ('h001','2026-10','target-assign-price','sandbox_invoice',1790812800000,'fixture','fixture',0);",
        )
        .execute(pool.raw())
        .await
        .unwrap();
        let holding = target_holding("h001").unwrap();
        let mut c = pool.raw().acquire().await.unwrap();
        let read = read_target_assignment(&mut c, &holding, "2026-10")
            .await
            .unwrap();
        let assignment = read.assignment.as_ref().unwrap();
        assert_eq!(assignment.effective_month, "2026-10");
        assert_eq!(assignment.mode, "sandbox_invoice");
        assert_eq!(assignment.price_id, "target-assign-price");
        assert_eq!(assignment.service_started_at, 1_790_812_800_000);
        let price = read.price.as_ref().unwrap();
        assert_eq!(price.id, "target-assign-price");
        assert_eq!(price.included_seats, Some(0));
        assert_eq!(price.seat_monthly_satang, Some(49_900));
        assert_eq!(price.storage_allowance_mode, "per_paid_seat_time");
        // Actual TypeScript target application mapping with the same rows.
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..");
        let application = root.join("modules/billing/server/src/application/target.ts");
        let script = r#"const {calculateTargetBillingPeriod}=await import(process.argv[1]);
const assignment={holding_id:'h001',effective_month:'2026-10',price_id:'target-assign-price',mode:'sandbox_invoice',service_started_at:'1790812800000'};
const price={id:'target-assign-price',effective_month:'2026-10',base_monthly_satang:'0',included_original_bytes:'20000000000',storage_satang_per_gb_month:'500',ai_markup_percent:10,seat_terms_status:'defined',included_seats:0,seat_monthly_satang:'49900',storage_allowance_mode:'per_paid_seat_time',rating_enabled:true};
const empty={rows:[],rowCount:0};
const repo=new Proxy({assignment:async()=>({rows:[assignment],rowCount:1}),assignedPrice:async()=>({rows:[price],rowCount:1})},{get:(target,key)=>key in target?target[key]:async()=>empty});
const result=await calculateTargetBillingPeriod(repo,'h001','2026-10',1792022400000);
process.stdout.write(JSON.stringify({assignment:result.assignment,price:result.price,state:result.state,missing:result.completeness.missing}));"#;
        let output =
            std::process::Command::new(std::env::var("ERPX_BUN_BIN").expect("pinned Bun required"))
                .current_dir(root)
                .args(["--conditions=react-server", "-e", script])
                .arg(application)
                .output()
                .unwrap();
        assert!(
            output.status.success(),
            "actual TS target mapping oracle: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        let ts: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
        assert_eq!(
            ts["assignment"]["effectiveMonth"],
            assignment.effective_month
        );
        assert_eq!(ts["assignment"]["mode"], assignment.mode);
        assert_eq!(ts["assignment"]["priceId"], assignment.price_id);
        assert_eq!(
            ts["assignment"]["serviceStartedAt"],
            assignment.service_started_at
        );
        assert_eq!(ts["price"]["id"], price.id);
        assert_eq!(ts["price"]["includedSeats"], 0);
        assert_eq!(ts["price"]["seatMonthlySatang"], 49_900);
        assert_eq!(ts["price"]["storageAllowanceMode"], "per_paid_seat_time");
        assert_eq!(ts["state"], "held");
        assert!(
            ts["missing"]
                .as_array()
                .unwrap()
                .iter()
                .any(|value| value == "meter_snapshot_missing")
        );
    });
}

#[test]
fn target_rollout_readiness_reads_control_evidence_and_isolates_holdings() {
    with_database(|pool| async move {
        migrate(&pool).await;
        sqlx::raw_sql(
            r#"INSERT INTO holding_bindings(holding_id,slug,display_name,write_binding,read_binding,files_binding,status) VALUES
                 ('h001','acme','Acme','write-h001','read-h001','files-h001','active'),
                 ('h002','northstar','Northstar','write-h002','read-h002','files-h002','active');
               INSERT INTO billing_accounts(holding_id,version,customer_id,payment_mode,created_at) VALUES
                 ('h001',1,'customer-1','manual',100),
                 ('h002',1,'customer-2','manual',100);
               INSERT INTO billing_target_prices
                 (id,effective_month,base_monthly_satang,included_original_bytes,storage_satang_per_gb_month,ai_markup_percent,created_at,created_by,seat_terms_status,included_seats,seat_monthly_satang,storage_allowance_mode,rating_enabled) VALUES
                 ('price-sep','2026-09',0,10000000000,500,10,0,'fixture','defined',0,49900,'per_paid_seat_time',TRUE),
                 ('price-oct','2026-10',0,20000000000,500,10,0,'fixture','defined',0,49900,'per_paid_seat_time',TRUE);
               INSERT INTO billing_target_assignments
                 (holding_id,effective_month,price_id,mode,service_started_at,assigned_by,reason,created_at) VALUES
                 ('h001','2026-10','price-oct','shadow',1788195600000,'fixture','fixture',0),
                 ('h002','2026-10','price-oct','shadow',1788195600000,'fixture','fixture',0);
               INSERT INTO billing_usage_snapshots
                 (holding_id,month,snapshot_id,refreshed_at,source_count,ai_coverage,storage_coverage,unreconciled_originals) VALUES
                 ('h001','2026-08','h1-aug',1234,1,'measured','measured',0),
                 ('h001','2026-09','h1-sep',1234,1,'measured','measured',0),
                 ('h002','2026-08','h2-aug',1234,1,'measured','measured',0),
                 ('h002','2026-09','h2-sep',1234,1,'measured','measured',0);
               INSERT INTO billing_evidence
                 (id,holding_id,filename,mime,size,sha256,actor,created_at,object_key,detected_mime,source_state,scanned_at,scanner_definition_at) VALUES
                 ('evidence-h1','h001','cost.pdf','application/pdf',10,repeat('a',64),'fixture',100,'h001/evidence-h1','application/pdf','available',100,100),
                 ('evidence-h2','h002','cost.pdf','application/pdf',10,repeat('b',64),'fixture',100,'h002/evidence-h2','application/pdf','available',100,100);
               INSERT INTO billing_target_rated_periods
                 (holding_id,month,price_id,assignment_month,mode,meter_snapshot_id,service_start,service_end,state,missing_json,lines_json,total_satang,rated_at) VALUES
                 ('h001','2026-08','price-oct','2026-10','shadow','h1-aug',1788195600000,1790787600000,'ready','[]',
                  $j1$[{"kind":"ai","sourceKey":"ai-1","fundingSource":"erpx","amountSatang":22000,"verifiedProviderCostSatang":20000},{"kind":"ai","sourceKey":"ai-2","fundingSource":"erpx","amountSatang":0,"verifiedProviderCostSatang":null}]$j1$,1000000,100),
                 ('h001','2026-09','price-oct','2026-10','shadow','h1-sep',1788195600000,1790787600000,'ready','[]',
                  $j2$[{"kind":"ai","sourceKey":"ai-1","fundingSource":"erpx","amountSatang":22000,"verifiedProviderCostSatang":20000}]$j2$,1000000,100),
                 ('h002','2026-08','price-oct','2026-10','shadow','h2-aug',1788195600000,1790787600000,'ready','[]',
                  $j3$[{"kind":"ai","sourceKey":"ai-2","fundingSource":"erpx","amountSatang":999,"verifiedProviderCostSatang":777}]$j3$,9999999,100),
                 ('h002','2026-09','price-oct','2026-10','shadow','h2-sep',1788195600000,1790787600000,'ready','[]',
                  $j4$[{"kind":"ai","sourceKey":"ai-2","fundingSource":"erpx","amountSatang":999,"verifiedProviderCostSatang":777}]$j4$,9999999,100);
               INSERT INTO billing_target_operating_costs
                 (holding_id,month,category,amount_satang,evidence_id,verified_by,verified_at) VALUES
                 ('h001','2026-08','infrastructure',25000,'evidence-h1','fixture',100),
                 ('h001','2026-08','backup',25000,'evidence-h1','fixture',100),
                 ('h001','2026-08','stripe',25000,'evidence-h1','fixture',100),
                 ('h001','2026-08','support',25000,'evidence-h1','fixture',100),
                 ('h001','2026-09','infrastructure',25000,'evidence-h1','fixture',100),
                 ('h001','2026-09','backup',25000,'evidence-h1','fixture',100),
                 ('h001','2026-09','stripe',25000,'evidence-h1','fixture',100),
                 ('h001','2026-09','support',25000,'evidence-h1','fixture',100),
                 ('h002','2026-08','infrastructure',1000000,'evidence-h2','fixture',100),
                 ('h002','2026-08','backup',1000000,'evidence-h2','fixture',100),
                 ('h002','2026-08','stripe',1000000,'evidence-h2','fixture',100),
                 ('h002','2026-08','support',1000000,'evidence-h2','fixture',100),
                 ('h002','2026-09','infrastructure',1000000,'evidence-h2','fixture',100),
                 ('h002','2026-09','backup',1000000,'evidence-h2','fixture',100),
                 ('h002','2026-09','stripe',1000000,'evidence-h2','fixture',100),
                 ('h002','2026-09','support',1000000,'evidence-h2','fixture',100);
               INSERT INTO billing_target_capacity_reviews
                 (holding_id,effective_month,projected_original_bytes,primary_available_bytes,backup_available_bytes,reserved_bytes,company_limit_bytes,evidence_id,approved_by,reason,approved_at) VALUES
                 ('h001','2026-10',10000000000,30000000000,30000000000,1000000000,25000000000,'evidence-h1','fixture','fixture',100),
                 ('h002','2026-10',99000000000,200000000000,200000000000,1000000000,200000000000,'evidence-h2','fixture','fixture',100);"#,
        )
        .execute(pool.raw())
        .await
        .unwrap();
        let now = TimestampMillis::new(1_790_787_600_000);
        let mut c = pool.raw().acquire().await.unwrap();
        let h001 = HoldingId::new("h001").unwrap();
        let read = erpx_billing_server::public::target_rollout::read_target_rollout_readiness(
            &mut c,
            &h001,
            "2026-10",
            8_000,
            now,
            20_000_000_000,
        )
        .await
        .unwrap();
        assert!(read.ready, "{:?}", read.blockers);
        assert!(read.blockers.is_empty());
        assert_eq!(
            read.shadow_months,
            ["2026-08".to_owned(), "2026-09".to_owned()]
        );
        assert_eq!(read.margins.len(), 2);
        assert_eq!(read.margins[0].rated_revenue_satang, Some(1_000_000));
        assert_eq!(
            read.margins[0].verified_provider_ai_cost_satang,
            Some(20_000)
        );
        assert_eq!(
            read.margins[0].verified_operating_cost_satang,
            Some(100_000)
        );
        assert_eq!(read.margins[0].gross_margin_bps, Some(8_800));
        assert!(read.margins[0].missing_costs.is_empty());
        assert!(read.capacity.reviewed);
        assert_eq!(read.capacity.projected_original_bytes, Some(10_000_000_000));
        assert_eq!(read.capacity.company_limit_bytes, Some(25_000_000_000));

        let h002 = HoldingId::new("h002").unwrap();
        let foreign = erpx_billing_server::public::target_rollout::read_target_rollout_readiness(
            &mut c,
            &h002,
            "2026-10",
            8_000,
            now,
            20_000_000_000,
        )
        .await
        .unwrap();
        assert!(!foreign.ready);
        assert_eq!(
            foreign.blockers,
            [
                "margin_below_threshold:2026-08",
                "margin_below_threshold:2026-09"
            ]
        );
        assert_eq!(foreign.margins[0].rated_revenue_satang, Some(9_999_999));
        assert_eq!(
            foreign.margins[0].verified_provider_ai_cost_satang,
            Some(777)
        );
        assert_eq!(
            foreign.margins[0].verified_operating_cost_satang,
            Some(4_000_000)
        );
        assert_eq!(foreign.margins[0].gross_margin_bps, Some(5_999));
        assert_eq!(
            foreign.capacity.projected_original_bytes,
            Some(99_000_000_000)
        );
    });
}

#[test]
fn target_billing_period_reads_control_evidence_and_isolates_holdings() {
    with_database(|pool| async move {
        migrate(&pool).await;
        sqlx::raw_sql(
            r#"INSERT INTO holding_bindings(holding_id,slug,display_name,write_binding,read_binding,files_binding,status) VALUES
                 ('h001','acme','Acme','write-h001','read-h001','files-h001','active'),
                 ('h002','northstar','Northstar','write-h002','read-h002','files-h002','active');
               INSERT INTO billing_accounts(holding_id,version,customer_id,payment_mode,created_at) VALUES
                 ('h001',1,'customer-1','manual',100),
                 ('h002',1,'customer-2','manual',100);
               INSERT INTO billing_target_prices
                 (id,effective_month,base_monthly_satang,included_original_bytes,storage_satang_per_gb_month,ai_markup_percent,created_at,created_by,seat_terms_status,included_seats,seat_monthly_satang,storage_allowance_mode,rating_enabled) VALUES
                 ('price-1','2026-10',149000,20000000000,500,10,0,'fixture','defined',0,49900,'per_paid_seat_time',TRUE);
               INSERT INTO billing_target_assignments
                 (holding_id,effective_month,price_id,mode,service_started_at,assigned_by,reason,created_at) VALUES
                 ('h001','2026-10','price-1','sandbox_invoice',1790787600000,'fixture','fixture',0),
                 ('h002','2026-10','price-1','sandbox_invoice',1790787600000,'fixture','fixture',0);
               INSERT INTO billing_target_sandbox_holdings(holding_id,designated_by,reason,designated_at) VALUES
                 ('h001','fixture','fixture',0);
               INSERT INTO billing_usage_snapshots
                 (holding_id,month,snapshot_id,refreshed_at,source_count,ai_coverage,storage_coverage,unreconciled_originals,seat_coverage,seat_source_count,active_seat_count,active_seat_observed_at) VALUES
                 ('h001','2026-10','snap-1',1790000000000,3,'measured','measured',0,'measured',2,3,1790000000000),
                 ('h001','2026-11','snap-now',1793595600000,0,'measured','measured',0,'measured',0,3,1793595600000),
                 ('h002','2026-10','snap-h2',1790000000000,0,'measured','measured',0,'measured',0,NULL,NULL);
               INSERT INTO billing_evidence
                 (id,holding_id,filename,mime,size,sha256,actor,created_at,object_key,detected_mime,source_state,scanned_at,scanner_definition_at) VALUES
                 ('evidence-h1','h001','cost.pdf','application/pdf',10,repeat('e',64),'fixture',100,'h001/evidence-h1','application/pdf','available',100,100),
                 ('evidence-h2','h002','cost.pdf','application/pdf',10,repeat('f',64),'fixture',100,'h002/evidence-h2','application/pdf','available',100,100);
               INSERT INTO billing_usage_meters
                 (holding_id,month,source_key,company_id,company_name,branch_id,branch_name,meter_kind,funding_source,pricing_status,quantity,input_tokens,output_tokens,average_daily_bytes,active_at_period_end,snapshot_id,request_status,gateway_status,provider,model,units_json,cost_status,verified_cost_satang,cost_evidence_key,cost_reconciled_at,active_from,active_until,byte_milliseconds) VALUES
                 ('h001','2026-10',repeat('a',64),'company-1','Acme',NULL,NULL,'ai','erpx','unpriced',1,100,50,0,FALSE,'snap-1','succeeded','succeeded','openai','gpt','{"input":100}','reconciled',1000,NULL,100,NULL,NULL,NULL),
                 ('h001','2026-10',repeat('b',64),'company-1','Acme',NULL,NULL,'ai','byok','unpriced',1,80,20,0,FALSE,'snap-1','succeeded','succeeded',NULL,NULL,NULL,'not_applicable',NULL,NULL,NULL,NULL,NULL,NULL),
                 ('h001','2026-10',repeat('c',64),'company-1','Acme',NULL,NULL,'storage','erpx','unpriced',20000000000,0,0,0,TRUE,'snap-1',NULL,NULL,NULL,NULL,NULL,'not_applicable',NULL,NULL,NULL,1790787600000,1793466000000,864000000000000);
               INSERT INTO billing_seat_usage(holding_id,month,user_key,intervals_json,snapshot_id) VALUES
                 ('h001','2026-10',repeat('1',64),'[[1790787600000,1791651600000]]','snap-1'),
                 ('h001','2026-10',repeat('2',64),'[[1791224400000,1792088400000]]','snap-1');
               INSERT INTO billing_target_operating_costs
                 (holding_id,month,category,amount_satang,evidence_id,verified_by,verified_at) VALUES
                 ('h001','2026-10','infrastructure',10000,'evidence-h1','fixture',100),
                 ('h001','2026-10','backup',10000,'evidence-h1','fixture',100),
                 ('h001','2026-10','stripe',10000,'evidence-h1','fixture',100),
                 ('h001','2026-10','support',10000,'evidence-h1','fixture',100),
                 ('h002','2026-10','infrastructure',20000,'evidence-h2','fixture',100),
                 ('h002','2026-10','backup',20000,'evidence-h2','fixture',100),
                 ('h002','2026-10','stripe',20000,'evidence-h2','fixture',100),
                 ('h002','2026-10','support',20000,'evidence-h2','fixture',100);
               INSERT INTO billing_target_provider_costs
                 (holding_id,month,source_key,provider,statement_id,original_currency,original_minor,fx_numerator,fx_denominator,provider_cost_satang,evidence_id,verified_by,verified_at) VALUES
                 ('h001','2026-10',repeat('a',64),'openai','statement-1','USD',1000,1,1,1000,'evidence-h1','fixture',100);
               INSERT INTO billing_target_statements
                 (holding_id,month,provider,statement_id,evidence_id,provider_total_minor,original_currency,reconciled_total_minor,verified_by,verified_at) VALUES
                 ('h001','2026-10','openai','statement-1','evidence-h1',1000,'USD',1000,'fixture',100);
               INSERT INTO billing_target_extras
                 (id,holding_id,month,kind,description,amount_satang,service_start,service_end,evidence_id,approved_by,approval_reason,approved_at) VALUES
                 ('extra-1','h001','2026-10','setup','Onboarding',5000,1790787600000,1793466000000,'evidence-h1','fixture','fixture',100);"#,
        )
        .execute(pool.raw())
        .await
        .unwrap();
        let now = TimestampMillis::new(1_793_595_600_000);
        let mut c = pool.raw().acquire().await.unwrap();
        let h001 = HoldingId::new("h001").unwrap();
        let read = erpx_billing_server::public::target::read_target_billing_period(
            &mut c, &h001, "2026-10", now,
        )
        .await
        .unwrap();
        assert_eq!(read.state, "ready", "{:?}", read.completeness.missing);
        assert!(read.completeness.ready);
        assert!(read.completeness.missing.is_empty());
        assert!(read.approval.eligible, "{:?}", read.approval.blockers);
        assert!(read.approval.blockers.is_empty());
        let assignment = read.assignment.as_ref().unwrap();
        assert_eq!(assignment.price_id, "price-1");
        assert_eq!(assignment.mode, "sandbox_invoice");
        assert_eq!(
            read.price.as_ref().unwrap().included_original_bytes,
            20_000_000_000
        );
        let measured = &read.measured_evidence;
        assert_eq!(measured.snapshot.as_ref().unwrap().id, "snap-1");
        assert_eq!(measured.ai.requests, Some(2));
        assert_eq!(measured.ai.platform_succeeded, 1);
        assert_eq!(measured.ai.platform_verified, 1);
        assert_eq!(measured.ai.byok, 1);
        assert_eq!(measured.ai.verified_provider_cost_satang, Some(1000));
        assert_eq!(measured.ai.total_provider_cost_satang, Some(1000));
        assert_eq!(measured.storage.original_count, Some(1));
        assert_eq!(
            measured.storage.byte_milliseconds.as_deref(),
            Some("864000000000000")
        );
        assert_eq!(measured.seats.distinct_users, Some(2));
        assert_eq!(measured.seats.coverage, "measured");
        assert_eq!(measured.seats.active_now.status, "measured");
        assert_eq!(measured.seats.active_now.count, Some(3));
        assert_eq!(measured.operating_costs.total_verified_satang, Some(40000));
        let kinds = read
            .lines
            .iter()
            .map(|line| line.kind.as_str())
            .collect::<Vec<_>>();
        assert_eq!(
            kinds,
            [
                "base", "storage", "seat", "seat", "seat", "storage", "ai", "ai", "extra"
            ]
        );
        let ai_lines = read
            .lines
            .iter()
            .filter(|line| line.kind == "ai")
            .collect::<Vec<_>>();
        assert_eq!(ai_lines[0].amount_satang, Some(1100));
        assert_eq!(ai_lines[1].amount_satang, Some(0));
        assert_eq!(ai_lines[0].reconciliation_status, "verified");
        assert_eq!(ai_lines[1].reconciliation_status, "not_required");
        assert_eq!(read.lines.last().unwrap().amount_satang, Some(5000));
        assert_eq!(read.statement_reconciliation.len(), 1);
        assert_eq!(read.statement_reconciliation[0].status, "verified");
        assert_eq!(read.sources.len(), 6);
        assert_eq!(
            read.total_satang,
            Some(
                read.lines
                    .iter()
                    .map(|line| line.amount_satang.unwrap_or(0))
                    .sum::<i64>()
            )
        );
        assert!(read.total_satang.unwrap() > 149_000);

        let h002 = HoldingId::new("h002").unwrap();
        let foreign = erpx_billing_server::public::target::read_target_billing_period(
            &mut c, &h002, "2026-10", now,
        )
        .await
        .unwrap();
        assert_eq!(foreign.state, "ready");
        assert!(foreign.completeness.missing.is_empty());
        assert_eq!(foreign.measured_evidence.ai.requests, Some(0));
        assert_eq!(
            foreign.measured_evidence.ai.total_provider_cost_satang,
            Some(0)
        );
        assert_eq!(foreign.measured_evidence.storage.original_count, Some(0));
        assert_eq!(foreign.measured_evidence.seats.distinct_users, Some(0));
        assert_eq!(
            foreign
                .measured_evidence
                .operating_costs
                .total_verified_satang,
            Some(80000)
        );
        assert_eq!(
            foreign.approval.blockers,
            ["sandbox_designation_or_rollout_approval_missing"]
        );
        assert!(!foreign.approval.eligible);
        assert!(foreign.statement_reconciliation.is_empty());
        assert_eq!(
            foreign
                .lines
                .iter()
                .filter(|line| line.kind == "ai")
                .count(),
            0
        );
        assert_eq!(foreign.sources.len(), 0);
    });
}

#[test]
fn target_assignment_command_is_immutable_replayable_and_owner_scoped() {
    with_database(|pool| async move {
        migrate(&pool).await;
        sqlx::raw_sql(
            "INSERT INTO holding_bindings(holding_id,slug,display_name,write_binding,read_binding,files_binding,status) VALUES \
             ('h001','acme','Acme','write-h001','read-h001','files-h001','active'),\
             ('h002','northstar','Northstar','write-h002','read-h002','files-h002','active');\
             INSERT INTO billing_accounts(holding_id,version,customer_id,payment_mode,created_at) VALUES \
             ('h001',3,'customer-1','manual',100),\
             ('h002',1,'customer-2','manual',100);\
             INSERT INTO billing_target_prices\
             (id,effective_month,base_monthly_satang,included_original_bytes,storage_satang_per_gb_month,ai_markup_percent,created_at,created_by,seat_terms_status,included_seats,seat_monthly_satang,storage_allowance_mode,rating_enabled) VALUES \
             ('price-current','2026-12',0,20000000000,500,10,0,'fixture','defined',0,49900,'per_paid_seat_time',TRUE),\
             ('price-sandbox','2027-02',0,20000000000,500,10,0,'fixture','defined',0,49900,'per_paid_seat_time',TRUE),\
             ('price-future','2027-03',0,20000000000,500,10,0,'fixture','defined',0,49900,'per_paid_seat_time',TRUE);",
        )
        .execute(pool.raw())
        .await
        .unwrap();
        use erpx_billing_server::public::target_command::AssignTarget;
        let now = TimestampMillis::new(1_799_989_200_000);
        let owner = |holding: &str| BillingActor {
            user_id: UserId::new("owner").unwrap(),
            assignment_id: AssignmentId::new("assignment").unwrap(),
            holding_id: Some(HoldingId::new(holding).unwrap()),
            platform: false,
            role: "holding_owner".into(),
            expires_at: None,
        };
        let command =
            |command_key: &str, version: i64, month: &str, mode: &str, price: Option<&str>| {
                AssignTarget {
                    key: key(command_key),
                    expected_version: version,
                    reason: "Reviewed target assignment".into(),
                    target_month: month.into(),
                    target_mode: mode.into(),
                    price_id: price.map(|id| RecordId::new(id).unwrap()),
                }
            };
        let h001 = HoldingId::new("h001").unwrap();
        let first = run_assign(
            &pool,
            &owner("h001"),
            &h001,
            &command("target:assign:shadow-1", 3, "2026-12", "shadow", None),
            now,
        )
        .await
        .unwrap();
        assert_eq!(first.result_json, "{\"ok\":true}");
        let assignment: (String, String, i64) = sqlx::query_as(
            "SELECT price_id,mode,service_started_at FROM billing_target_assignments \
             WHERE holding_id='h001' AND effective_month='2026-12'",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(
            assignment,
            ("price-current".into(), "shadow".into(), 1_796_058_000_000)
        );
        let version: i32 =
            sqlx::query_scalar("SELECT version FROM billing_accounts WHERE holding_id='h001'")
                .fetch_one(pool.raw())
                .await
                .unwrap();
        assert_eq!(version, 4);
        let replay = run_assign(
            &pool,
            &owner("h001"),
            &h001,
            &command("target:assign:shadow-1", 3, "2026-12", "shadow", None),
            now,
        )
        .await
        .unwrap();
        assert_eq!(replay, first);
        let conflict = run_assign(
            &pool,
            &owner("h001"),
            &h001,
            &command("target:assign:shadow-1", 3, "2026-12", "shadow", None),
            now,
        )
        .await;
        assert!(
            conflict.is_ok(),
            "replay with the same identity stays stable"
        );
        let changed = run_assign(
            &pool,
            &owner("h001"),
            &h001,
            &AssignTarget {
                reason: "A different reviewed request".into(),
                ..command("target:assign:shadow-1", 3, "2026-12", "shadow", None)
            },
            now,
        )
        .await
        .expect_err("a different identity for the same key conflicts");
        assert_eq!(business(changed).code, "KEY_CONFLICT");

        let duplicate = run_assign(
            &pool,
            &owner("h001"),
            &h001,
            &command("target:assign:shadow-2", 4, "2026-12", "shadow", None),
            now,
        )
        .await
        .expect_err("the month assignment is immutable");
        assert_eq!(business(duplicate).code, "TARGET_ASSIGNMENT_EXISTS");
        let backdate = run_assign(
            &pool,
            &owner("h001"),
            &h001,
            &command(
                "target:assign:backdate",
                4,
                "2026-12",
                "sandbox_invoice",
                None,
            ),
            now,
        )
        .await
        .expect_err("sandbox invoice assignments cannot be backdated");
        assert_eq!(business(backdate).code, "TARGET_BACKDATE_FORBIDDEN");
        let not_ready = run_assign(
            &pool,
            &owner("h001"),
            &h001,
            &command(
                "target:assign:sandbox-1",
                4,
                "2027-02",
                "sandbox_invoice",
                None,
            ),
            now,
        )
        .await
        .expect_err("sandbox assignment needs designation or rollout evidence");
        assert_eq!(business(not_ready).code, "TARGET_ROLLOUT_NOT_READY");
        sqlx::query(
            "INSERT INTO billing_target_sandbox_holdings(holding_id,designated_by,reason,designated_at) \
             VALUES ('h001','fixture','fixture',1)",
        )
        .execute(pool.raw())
        .await
        .unwrap();
        run_assign(
            &pool,
            &owner("h001"),
            &h001,
            &command(
                "target:assign:sandbox-2",
                4,
                "2027-02",
                "sandbox_invoice",
                None,
            ),
            now,
        )
        .await
        .unwrap();
        let sandbox: (String, String, i64) = sqlx::query_as(
            "SELECT price_id,mode,service_started_at FROM billing_target_assignments \
             WHERE holding_id='h001' AND effective_month='2027-02'",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(
            sandbox,
            (
                "price-sandbox".into(),
                "sandbox_invoice".into(),
                1_801_414_800_000
            )
        );

        let h002 = HoldingId::new("h002").unwrap();
        let h002_not_ready = run_assign(
            &pool,
            &owner("h002"),
            &h002,
            &command(
                "target:assign:h2-sandbox",
                1,
                "2027-03",
                "sandbox_invoice",
                Some("price-future"),
            ),
            now,
        )
        .await
        .expect_err("h002 has no designation or rollout yet");
        assert_eq!(business(h002_not_ready).code, "TARGET_ROLLOUT_NOT_READY");
        sqlx::query(
            "INSERT INTO billing_target_rollout_approvals\
             (holding_id,effective_month,shadow_month_1,shadow_month_2,minimum_margin_bps,approved_by,reason,approved_at) \
             VALUES ('h002','2027-02','2026-12','2027-01',8000,'fixture','fixture',1)",
        )
        .execute(pool.raw())
        .await
        .unwrap();
        run_assign(
            &pool,
            &owner("h002"),
            &h002,
            &command(
                "target:assign:h2-sandbox",
                1,
                "2027-03",
                "sandbox_invoice",
                Some("price-future"),
            ),
            now,
        )
        .await
        .unwrap();
        let h002_version: i32 =
            sqlx::query_scalar("SELECT version FROM billing_accounts WHERE holding_id='h002'")
                .fetch_one(pool.raw())
                .await
                .unwrap();
        assert_eq!(h002_version, 2);
        let cross_holding = run_assign(
            &pool,
            &owner("h001"),
            &h002,
            &command(
                "target:assign:cross",
                2,
                "2027-03",
                "shadow",
                Some("price-future"),
            ),
            now,
        )
        .await
        .expect_err("a Holding owner cannot assign another Holding");
        assert_eq!(business(cross_holding).code, "FORBIDDEN");
        let platform = BillingActor {
            platform: true,
            role: "platform_admin".into(),
            holding_id: None,
            ..owner("h001")
        };
        let platform_denied = run_assign(
            &pool,
            &platform,
            &h001,
            &command(
                "target:assign:platform",
                6,
                "2027-03",
                "shadow",
                Some("price-future"),
            ),
            now,
        )
        .await
        .expect_err("target assignment is a Holding-owner command");
        assert_eq!(business(platform_denied).code, "FORBIDDEN");
        let assignments: i64 =
            sqlx::query_scalar("SELECT count(*) FROM billing_target_assignments")
                .fetch_one(pool.raw())
                .await
                .unwrap();
        assert_eq!(assignments, 3);
        let audit: i64 = sqlx::query_scalar("SELECT count(*) FROM billing_audit")
            .fetch_one(pool.raw())
            .await
            .unwrap();
        assert_eq!(audit, 3);
        let receipts: i64 = sqlx::query_scalar("SELECT count(*) FROM billing_receipts")
            .fetch_one(pool.raw())
            .await
            .unwrap();
        assert_eq!(receipts, 3);
    });
}

#[test]
fn target_evidence_commands_are_immutable_month_gated_and_owner_scoped() {
    with_database(|pool| async move {
        migrate(&pool).await;
        sqlx::raw_sql(
            "INSERT INTO holding_bindings(holding_id,slug,display_name,write_binding,read_binding,files_binding,status) VALUES \
             ('h001','acme','Acme','write-h001','read-h001','files-h001','active'),\
             ('h002','northstar','Northstar','write-h002','read-h002','files-h002','active');\
             INSERT INTO billing_accounts(holding_id,version,customer_id,payment_mode,created_at) VALUES \
             ('h001',2,'customer-1','manual',100),\
             ('h002',1,'customer-2','manual',100);\
             INSERT INTO billing_evidence\
             (id,holding_id,filename,mime,size,sha256,actor,created_at,object_key,detected_mime,source_state,scanned_at,scanner_definition_at) VALUES \
             ('evidence-h1','h001','cost.pdf','application/pdf',10,repeat('a',64),'fixture',100,'h001/evidence-h1','application/pdf','available',100,100),\
             ('evidence-h2','h002','cost.pdf','application/pdf',10,repeat('b',64),'fixture',100,'h002/evidence-h2','application/pdf','available',100,100),\
             ('evidence-bad','h001','bad.pdf','application/pdf',10,repeat('c',64),'fixture',100,'h001/evidence-bad','application/pdf','quarantined',NULL,NULL);",
        )
        .execute(pool.raw())
        .await
        .unwrap();
        use erpx_billing_server::public::target_evidence_command::{
            BillingTargetEvidenceCommand, RecordOperatingCost, ReviewTargetCapacity,
        };
        let now = TimestampMillis::new(1_802_667_600_000);
        let owner = |holding: &str| BillingActor {
            user_id: UserId::new("owner").unwrap(),
            assignment_id: AssignmentId::new("assignment").unwrap(),
            holding_id: Some(HoldingId::new(holding).unwrap()),
            platform: false,
            role: "holding_owner".into(),
            expires_at: None,
        };
        let operating = |key_value: &str, version: i64, month: &str, evidence: &str| {
            BillingTargetEvidenceCommand::OperatingCost(RecordOperatingCost {
                key: key(key_value),
                expected_version: version,
                reason: "Reviewed actual operating cost".into(),
                target_month: month.into(),
                category: "infrastructure".into(),
                amount_satang: 12_500,
                evidence_id: RecordId::new(evidence).unwrap(),
            })
        };
        let capacity = |key_value: &str, version: i64, month: &str| {
            BillingTargetEvidenceCommand::Capacity(ReviewTargetCapacity {
                key: key(key_value),
                expected_version: version,
                reason: "Reviewed primary and backup capacity".into(),
                target_month: month.into(),
                projected_original_bytes: 10_000_000_000,
                primary_available_bytes: 30_000_000_000,
                backup_available_bytes: 30_000_000_000,
                reserved_bytes: 1_000_000_000,
                company_limit_bytes: 25_000_000_000,
                evidence_id: RecordId::new("evidence-h1").unwrap(),
            })
        };
        let h001 = HoldingId::new("h001").unwrap();
        let first = run_evidence(
            &pool,
            &owner("h001"),
            &h001,
            &operating("target:operating:1", 2, "2027-01", "evidence-h1"),
            now,
        )
        .await
        .unwrap();
        assert_eq!(first.result_json, "{\"ok\":true}");
        let row: (String, i64, String) = sqlx::query_as(
            "SELECT category,amount_satang,verified_by FROM billing_target_operating_costs \
             WHERE holding_id='h001' AND month='2027-01'",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(row, ("infrastructure".into(), 12_500, "owner".into()));
        let version: i32 =
            sqlx::query_scalar("SELECT version FROM billing_accounts WHERE holding_id='h001'")
                .fetch_one(pool.raw())
                .await
                .unwrap();
        assert_eq!(version, 3);
        let replay = run_evidence(
            &pool,
            &owner("h001"),
            &h001,
            &operating("target:operating:1", 2, "2027-01", "evidence-h1"),
            now,
        )
        .await
        .unwrap();
        assert_eq!(replay, first);
        let duplicate = run_evidence(
            &pool,
            &owner("h001"),
            &h001,
            &operating("target:operating:2", 3, "2027-01", "evidence-h1"),
            now,
        )
        .await
        .expect_err("operating cost evidence is immutable");
        assert_eq!(business(duplicate).code, "OPERATING_COST_ALREADY_VERIFIED");
        let open_month = run_evidence(
            &pool,
            &owner("h001"),
            &h001,
            &operating("target:operating:open", 3, "2027-03", "evidence-h1"),
            now,
        )
        .await
        .expect_err("operating costs are recorded only after month end");
        assert_eq!(business(open_month).code, "MONTH_NOT_CLOSED");
        let bad_evidence = run_evidence(
            &pool,
            &owner("h001"),
            &h001,
            &operating("target:operating:bad", 3, "2027-01", "evidence-bad"),
            now,
        )
        .await
        .expect_err("quarantined evidence is not available");
        assert_eq!(business(bad_evidence).code, "EVIDENCE_REQUIRED");
        let cross_holding = run_evidence(
            &pool,
            &owner("h002"),
            &HoldingId::new("h002").unwrap(),
            &operating("target:operating:cross", 1, "2027-01", "evidence-h1"),
            now,
        )
        .await
        .expect_err("h001 evidence is not visible to h002");
        assert_eq!(business(cross_holding).code, "EVIDENCE_REQUIRED");

        let capacity_ok = run_evidence(
            &pool,
            &owner("h001"),
            &h001,
            &capacity("target:capacity:1", 3, "2027-04"),
            now,
        )
        .await
        .unwrap();
        assert_eq!(capacity_ok.result_json, "{\"ok\":true}");
        let reviewed: (i64, String) = sqlx::query_as(
            "SELECT projected_original_bytes,approved_by FROM billing_target_capacity_reviews \
             WHERE holding_id='h001' AND effective_month='2027-04'",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(reviewed, (10_000_000_000, "owner".into()));
        let duplicate_capacity = run_evidence(
            &pool,
            &owner("h001"),
            &h001,
            &capacity("target:capacity:2", 4, "2027-04"),
            now,
        )
        .await
        .expect_err("capacity evidence is immutable");
        assert_eq!(
            business(duplicate_capacity).code,
            "CAPACITY_ALREADY_REVIEWED"
        );
        let current_month = run_evidence(
            &pool,
            &owner("h001"),
            &h001,
            &capacity("target:capacity:current", 4, "2027-02"),
            now,
        )
        .await
        .expect_err("capacity review must precede the effective month");
        assert_eq!(business(current_month).code, "FUTURE_MONTH_REQUIRED");
        let platform = BillingActor {
            platform: true,
            role: "platform_admin".into(),
            holding_id: None,
            ..owner("h001")
        };
        let platform_denied = run_evidence(
            &pool,
            &platform,
            &h001,
            &capacity("target:capacity:platform", 4, "2027-05"),
            now,
        )
        .await
        .expect_err("target evidence is a Holding-owner command");
        assert_eq!(business(platform_denied).code, "FORBIDDEN");
        let stale = run_evidence(
            &pool,
            &owner("h001"),
            &h001,
            &capacity("target:capacity:stale", 3, "2027-05"),
            now,
        )
        .await
        .expect_err("stale account version conflicts");
        assert_eq!(business(stale).code, "VERSION_CONFLICT");
        let audit: i64 = sqlx::query_scalar("SELECT count(*) FROM billing_audit")
            .fetch_one(pool.raw())
            .await
            .unwrap();
        assert_eq!(audit, 2);
        let receipts: i64 = sqlx::query_scalar("SELECT count(*) FROM billing_receipts")
            .fetch_one(pool.raw())
            .await
            .unwrap();
        assert_eq!(receipts, 2);
    });
}

#[test]
fn approve_target_extra_requires_assignment_evidence_dates_and_records_audit() {
    with_database(|pool| async move {
        migrate(&pool).await;
        sqlx::raw_sql(
            "INSERT INTO holding_bindings(holding_id,slug,display_name,write_binding,read_binding,files_binding,status) VALUES \
             ('h001','acme','Acme','write-h001','read-h001','files-h001','active');\
             INSERT INTO billing_accounts(holding_id,version,customer_id,payment_mode,created_at) VALUES \
             ('h001',2,'customer-1','manual',100);\
             INSERT INTO billing_evidence\
             (id,holding_id,filename,mime,size,sha256,actor,created_at,object_key,detected_mime,source_state,scanned_at,scanner_definition_at) VALUES \
             ('evidence-extra','h001','quote.pdf','application/pdf',10,repeat('a',64),'fixture',100,'h001/evidence-extra','application/pdf','available',100,100),\
             ('evidence-bad','h001','bad.pdf','application/pdf',10,repeat('b',64),'fixture',100,'h001/evidence-bad','application/pdf','quarantined',NULL,NULL);\
             INSERT INTO billing_target_prices\
             (id,effective_month,base_monthly_satang,included_original_bytes,storage_satang_per_gb_month,ai_markup_percent,created_at,created_by,seat_terms_status,included_seats,seat_monthly_satang,storage_allowance_mode,rating_enabled) VALUES \
             ('price-extra','2027-01',0,20000000000,500,10,0,'fixture','defined',0,49900,'per_paid_seat_time',TRUE);\
             INSERT INTO billing_target_assignments\
             (holding_id,effective_month,price_id,mode,service_started_at,assigned_by,reason,created_at) VALUES \
             ('h001','2027-01','price-extra','sandbox_invoice',1798736400000,'fixture','fixture',0);",
        )
        .execute(pool.raw())
        .await
        .unwrap();
        use erpx_billing_server::public::target_evidence_command::{
            ApproveTargetExtra, BillingTargetEvidenceCommand,
        };
        let now = TimestampMillis::new(1_802_667_600_000);
        let owner = BillingActor {
            user_id: UserId::new("owner").unwrap(),
            assignment_id: AssignmentId::new("assignment").unwrap(),
            holding_id: Some(HoldingId::new("h001").unwrap()),
            platform: false,
            role: "holding_owner".into(),
            expires_at: None,
        };
        let extra = |key_value: &str,
                     version: i64,
                     month: &str,
                     kind: &str,
                     start: i64,
                     end: i64,
                     evidence: &str| {
            BillingTargetEvidenceCommand::Extra(ApproveTargetExtra {
                key: key(key_value),
                expected_version: version,
                reason: "Approved separately quoted service".into(),
                target_month: month.into(),
                extra_kind: kind.into(),
                amount_satang: 50_000,
                service_start: start,
                service_end: end,
                note: "Setup service for January".into(),
                evidence_id: RecordId::new(evidence).unwrap(),
            })
        };
        let h001 = HoldingId::new("h001").unwrap();
        let first = run_evidence(
            &pool,
            &owner,
            &h001,
            &extra(
                "target:extra:1",
                2,
                "2027-01",
                "setup",
                1_798_736_400_001,
                1_801_414_799_999,
                "evidence-extra",
            ),
            now,
        )
        .await
        .unwrap();
        assert_eq!(first.result_json, "{\"ok\":true}");
        let row: (String, i64, String, String) = sqlx::query_as(
            "SELECT kind,amount_satang,description,approved_by FROM billing_target_extras \
             WHERE holding_id='h001' AND month='2027-01'",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(
            row,
            (
                "setup".into(),
                50_000,
                "Setup service for January".into(),
                "owner".into()
            )
        );
        let version: i32 =
            sqlx::query_scalar("SELECT version FROM billing_accounts WHERE holding_id='h001'")
                .fetch_one(pool.raw())
                .await
                .unwrap();
        assert_eq!(version, 3);
        let replay = run_evidence(
            &pool,
            &owner,
            &h001,
            &extra(
                "target:extra:1",
                2,
                "2027-01",
                "setup",
                1_798_736_400_001,
                1_801_414_799_999,
                "evidence-extra",
            ),
            now,
        )
        .await
        .unwrap();
        assert_eq!(replay, first);
        let rows: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM billing_target_extras WHERE holding_id='h001' AND month='2027-01'",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(rows, 1);
        let dates = run_evidence(
            &pool,
            &owner,
            &h001,
            &extra(
                "target:extra:dates",
                3,
                "2027-01",
                "setup",
                1_798_736_000_000,
                1_801_414_799_999,
                "evidence-extra",
            ),
            now,
        )
        .await
        .expect_err("extra service dates must stay inside the month");
        assert_eq!(business(dates).code, "EXTRA_SERVICE_DATES");
        let missing_assignment = run_evidence(
            &pool,
            &owner,
            &h001,
            &extra(
                "target:extra:no-assignment",
                3,
                "2026-12",
                "setup",
                1_796_058_000_001,
                1_798_736_399_999,
                "evidence-extra",
            ),
            now,
        )
        .await
        .expect_err("target assignment is required before extra approval");
        assert_eq!(
            business(missing_assignment).code,
            "TARGET_ASSIGNMENT_REQUIRED"
        );
        let bad_evidence = run_evidence(
            &pool,
            &owner,
            &h001,
            &extra(
                "target:extra:bad-evidence",
                3,
                "2027-01",
                "support",
                1_798_736_400_001,
                1_801_414_799_999,
                "evidence-bad",
            ),
            now,
        )
        .await
        .expect_err("quarantined evidence is not available");
        assert_eq!(business(bad_evidence).code, "EVIDENCE_REQUIRED");
        let stale = run_evidence(
            &pool,
            &owner,
            &h001,
            &extra(
                "target:extra:stale",
                2,
                "2027-01",
                "support",
                1_798_736_400_001,
                1_801_414_799_999,
                "evidence-extra",
            ),
            now,
        )
        .await
        .expect_err("stale account version conflicts");
        assert_eq!(business(stale).code, "VERSION_CONFLICT");
        let platform = BillingActor {
            platform: true,
            role: "platform_admin".into(),
            holding_id: None,
            ..owner.clone()
        };
        let denied = run_evidence(
            &pool,
            &platform,
            &h001,
            &extra(
                "target:extra:platform",
                3,
                "2027-01",
                "support",
                1_798_736_400_001,
                1_801_414_799_999,
                "evidence-extra",
            ),
            now,
        )
        .await
        .expect_err("extra approval is a Holding-owner command");
        assert_eq!(business(denied).code, "FORBIDDEN");
        let audit: i64 = sqlx::query_scalar("SELECT count(*) FROM billing_audit")
            .fetch_one(pool.raw())
            .await
            .unwrap();
        let receipts: i64 = sqlx::query_scalar("SELECT count(*) FROM billing_receipts")
            .fetch_one(pool.raw())
            .await
            .unwrap();
        assert_eq!((audit, receipts), (1, 1));
    });
}

#[test]
fn target_provider_cost_and_statement_commands_verify_fx_evidence_and_totals() {
    with_database(|pool| async move {
        migrate(&pool).await;
        sqlx::raw_sql(
            "INSERT INTO holding_bindings(holding_id,slug,display_name,write_binding,read_binding,files_binding,status) VALUES \
             ('h001','acme','Acme','write-h001','read-h001','files-h001','active'),\
             ('h002','northstar','Northstar','write-h002','read-h002','files-h002','active');\
             INSERT INTO billing_accounts(holding_id,version,customer_id,payment_mode,created_at) VALUES \
             ('h001',2,'customer-1','manual',100),\
             ('h002',1,'customer-2','manual',100);\
             INSERT INTO billing_evidence\
             (id,holding_id,filename,mime,size,sha256,actor,created_at,object_key,detected_mime,source_state,scanned_at,scanner_definition_at) VALUES \
             ('evidence-h1','h001','cost.pdf','application/pdf',10,repeat('a',64),'fixture',100,'h001/evidence-h1','application/pdf','available',100,100),\
             ('evidence-bad','h001','bad.pdf','application/pdf',10,repeat('b',64),'fixture',100,'h001/evidence-bad','application/pdf','quarantined',NULL,NULL);\
             INSERT INTO billing_usage_snapshots\
             (holding_id,month,snapshot_id,refreshed_at,source_count,ai_coverage,storage_coverage,unreconciled_originals,seat_coverage,seat_source_count) VALUES \
             ('h001','2027-01','snap-1',100,1,'measured','measured',0,'unavailable',0);\
             INSERT INTO billing_usage_meters\
             (holding_id,month,source_key,company_id,company_name,meter_kind,funding_source,pricing_status,quantity,input_tokens,output_tokens,active_at_period_end,snapshot_id,request_status,gateway_status,provider,model,units_json,cost_status,verified_cost_satang,cost_reconciled_at) VALUES \
             ('h001','2027-01',repeat('a',64),'company-1','Acme','ai','erpx','unpriced',1,100,50,FALSE,'snap-1','succeeded','succeeded','openai','gpt','{\"input\":100}','reconciled',1000,100);",
        )
        .execute(pool.raw())
        .await
        .unwrap();
        use erpx_billing_server::public::target_provider_command::{
            BillingTargetProviderCommand, VerifyProviderCost, VerifyStatement,
        };
        let now = TimestampMillis::new(1_802_667_600_000);
        let owner = |holding: &str| BillingActor {
            user_id: UserId::new("owner").unwrap(),
            assignment_id: AssignmentId::new("assignment").unwrap(),
            holding_id: Some(HoldingId::new(holding).unwrap()),
            platform: false,
            role: "holding_owner".into(),
            expires_at: None,
        };
        let provider_cost = |key_value: &str,
                             version: i64,
                             source: &str,
                             provider: &str,
                             statement: &str,
                             currency: &str,
                             original: i64,
                             fx_num: i64,
                             cost: i64,
                             evidence: &str| {
            BillingTargetProviderCommand::ProviderCost(VerifyProviderCost {
                key: key(key_value),
                expected_version: version,
                reason: "Reviewed provider invoice and FX".into(),
                target_month: "2027-01".into(),
                source_key: source.into(),
                provider: provider.into(),
                statement_id: statement.into(),
                original_currency: currency.into(),
                original_minor: original,
                fx_numerator: fx_num,
                fx_denominator: 1,
                provider_cost_satang: cost,
                evidence_id: RecordId::new(evidence).unwrap(),
            })
        };
        let statement = |key_value: &str,
                         version: i64,
                         statement: &str,
                         currency: &str,
                         total: i64,
                         evidence: &str| {
            BillingTargetProviderCommand::Statement(VerifyStatement {
                key: key(key_value),
                expected_version: version,
                reason: "Reviewed provider statement".into(),
                target_month: "2027-01".into(),
                provider: "openai".into(),
                statement_id: statement.into(),
                original_currency: currency.into(),
                provider_total_minor: total,
                evidence_id: RecordId::new(evidence).unwrap(),
            })
        };
        let source = "a".repeat(64);
        let h001 = HoldingId::new("h001").unwrap();
        let first = run_provider(
            &pool,
            &owner("h001"),
            &h001,
            &provider_cost(
                "target:provider:1",
                2,
                &source,
                "openai",
                "stmt-1",
                "USD",
                1000,
                1,
                1000,
                "evidence-h1",
            ),
            now,
        )
        .await
        .unwrap();
        assert_eq!(first.result_json, "{\"ok\":true}");
        let row: (String, i64, i64, String) = sqlx::query_as(
            "SELECT statement_id,original_minor,provider_cost_satang,verified_by \
             FROM billing_target_provider_costs WHERE holding_id='h001' AND month='2027-01'",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(row, ("stmt-1".into(), 1000, 1000, "owner".into()));
        let version: i32 =
            sqlx::query_scalar("SELECT version FROM billing_accounts WHERE holding_id='h001'")
                .fetch_one(pool.raw())
                .await
                .unwrap();
        assert_eq!(version, 3);
        let unverified = run_provider(
            &pool,
            &owner("h001"),
            &h001,
            &provider_cost(
                "target:provider:unverified",
                3,
                &source,
                "other",
                "stmt-1",
                "USD",
                1000,
                1,
                1000,
                "evidence-h1",
            ),
            now,
        )
        .await
        .expect_err("provider must match the reconciled meter");
        assert_eq!(business(unverified).code, "PROVIDER_COST_UNVERIFIED");
        let fx = run_provider(
            &pool,
            &owner("h001"),
            &h001,
            &provider_cost(
                "target:provider:fx",
                3,
                &source,
                "openai",
                "stmt-1",
                "USD",
                1000,
                2,
                1000,
                "evidence-h1",
            ),
            now,
        )
        .await
        .expect_err("FX mismatch is rejected");
        assert_eq!(business(fx).code, "FX_MISMATCH");
        let bad_evidence = run_provider(
            &pool,
            &owner("h001"),
            &h001,
            &provider_cost(
                "target:provider:evidence",
                3,
                &source,
                "openai",
                "stmt-1",
                "USD",
                1000,
                1,
                1000,
                "evidence-bad",
            ),
            now,
        )
        .await
        .expect_err("quarantined evidence is not available");
        assert_eq!(business(bad_evidence).code, "EVIDENCE_REQUIRED");
        let duplicate = run_provider(
            &pool,
            &owner("h001"),
            &h001,
            &provider_cost(
                "target:provider:dup",
                3,
                &source,
                "openai",
                "stmt-1",
                "USD",
                1000,
                1,
                1000,
                "evidence-h1",
            ),
            now,
        )
        .await
        .expect_err("verified provider cost is immutable");
        assert_eq!(business(duplicate).code, "PROVIDER_COST_ALREADY_VERIFIED");
        let cross = run_provider(
            &pool,
            &owner("h002"),
            &HoldingId::new("h002").unwrap(),
            &provider_cost(
                "target:provider:cross",
                1,
                &source,
                "openai",
                "stmt-1",
                "USD",
                1000,
                1,
                1000,
                "evidence-h1",
            ),
            now,
        )
        .await
        .expect_err("h002 cannot use h001 meter");
        assert_eq!(business(cross).code, "PROVIDER_COST_UNVERIFIED");

        let statement_ok = run_provider(
            &pool,
            &owner("h001"),
            &h001,
            &statement(
                "target:statement:1",
                3,
                "stmt-1",
                "USD",
                1000,
                "evidence-h1",
            ),
            now,
        )
        .await
        .unwrap();
        assert_eq!(statement_ok.result_json, "{\"ok\":true}");
        let statement_row: (i64, i64) = sqlx::query_as(
            "SELECT provider_total_minor,reconciled_total_minor FROM billing_target_statements \
             WHERE holding_id='h001' AND month='2027-01' AND provider='openai' AND statement_id='stmt-1'",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(statement_row, (1000, 1000));
        let statement_dup = run_provider(
            &pool,
            &owner("h001"),
            &h001,
            &statement(
                "target:statement:dup",
                4,
                "stmt-1",
                "USD",
                1000,
                "evidence-h1",
            ),
            now,
        )
        .await
        .expect_err("statement verification is immutable");
        assert_eq!(business(statement_dup).code, "STATEMENT_ALREADY_VERIFIED");
        let statement_mismatch = run_provider(
            &pool,
            &owner("h001"),
            &h001,
            &statement(
                "target:statement:mismatch",
                4,
                "stmt-2",
                "USD",
                1000,
                "evidence-h1",
            ),
            now,
        )
        .await
        .expect_err("statement total must match source costs");
        assert_eq!(business(statement_mismatch).code, "STATEMENT_MISMATCH");
        let currency_mismatch = run_provider(
            &pool,
            &owner("h001"),
            &h001,
            &statement(
                "target:statement:currency",
                4,
                "stmt-1",
                "EUR",
                1000,
                "evidence-h1",
            ),
            now,
        )
        .await
        .expect_err("statement currency must match source costs");
        assert_eq!(business(currency_mismatch).code, "STATEMENT_MISMATCH");
        let platform = BillingActor {
            platform: true,
            role: "platform_admin".into(),
            holding_id: None,
            ..owner("h001")
        };
        let platform_denied = run_provider(
            &pool,
            &platform,
            &h001,
            &statement(
                "target:statement:platform",
                4,
                "stmt-1",
                "USD",
                1000,
                "evidence-h1",
            ),
            now,
        )
        .await
        .expect_err("provider evidence is a Holding-owner command");
        assert_eq!(business(platform_denied).code, "FORBIDDEN");
        let stale = run_provider(
            &pool,
            &owner("h001"),
            &h001,
            &statement(
                "target:statement:stale",
                3,
                "stmt-1",
                "USD",
                1000,
                "evidence-h1",
            ),
            now,
        )
        .await
        .expect_err("stale account version conflicts");
        assert_eq!(business(stale).code, "VERSION_CONFLICT");
        let audit: i64 = sqlx::query_scalar("SELECT count(*) FROM billing_audit")
            .fetch_one(pool.raw())
            .await
            .unwrap();
        assert_eq!(audit, 2);
        let receipts: i64 = sqlx::query_scalar("SELECT count(*) FROM billing_receipts")
            .fetch_one(pool.raw())
            .await
            .unwrap();
        assert_eq!(receipts, 2);
    });
}

#[test]
fn rate_target_appends_runs_and_replaces_only_unapproved_periods() {
    with_database(|pool| async move {
        migrate(&pool).await;
        sqlx::raw_sql(
            "INSERT INTO holding_bindings(holding_id,slug,display_name,write_binding,read_binding,files_binding,status) VALUES \
             ('h001','acme','Acme','write-h001','read-h001','files-h001','active'),\
             ('h002','northstar','Northstar','write-h002','read-h002','files-h002','active');\
             INSERT INTO billing_accounts(holding_id,version,customer_id,payment_mode,created_at) VALUES \
             ('h001',2,'customer-1','manual',100),\
             ('h002',1,'customer-2','manual',100);\
             INSERT INTO billing_target_prices\
             (id,effective_month,base_monthly_satang,included_original_bytes,storage_satang_per_gb_month,ai_markup_percent,created_at,created_by,seat_terms_status,included_seats,seat_monthly_satang,storage_allowance_mode,rating_enabled) VALUES \
             ('price-1','2026-12',149000,20000000000,500,10,0,'fixture','defined',0,49900,'per_paid_seat_time',TRUE);\
             INSERT INTO billing_target_assignments\
             (holding_id,effective_month,price_id,mode,service_started_at,assigned_by,reason,created_at) VALUES \
             ('h001','2027-01','price-1','shadow',1798736400000,'fixture','fixture',0),\
             ('h001','2027-03','price-1','shadow',1803834000000,'fixture','fixture',0);\
             INSERT INTO billing_usage_snapshots\
             (holding_id,month,snapshot_id,refreshed_at,source_count,ai_coverage,storage_coverage,unreconciled_originals,seat_coverage,seat_source_count) VALUES \
             ('h001','2027-01','snap-1',100,0,'measured','measured',0,'measured',0);",
        )
        .execute(pool.raw())
        .await
        .unwrap();
        use erpx_billing_server::public::target_rate_command::RateTarget;
        let now = TimestampMillis::new(1_802_667_600_000);
        let owner = |holding: &str| BillingActor {
            user_id: UserId::new("owner").unwrap(),
            assignment_id: AssignmentId::new(format!("assignment-{holding}")).unwrap(),
            holding_id: Some(HoldingId::new(holding).unwrap()),
            platform: false,
            role: "holding_owner".into(),
            expires_at: None,
        };
        let command = |key_value: &str, version: i64, month: &str| RateTarget {
            key: key(key_value),
            expected_version: version,
            reason: "Rated from reviewed target evidence".into(),
            target_month: month.into(),
        };
        let h001 = HoldingId::new("h001").unwrap();
        let first = run_rate_administrator(
            &pool,
            &owner("h001"),
            &h001,
            &command("target:rate:1", 2, "2027-01"),
            now,
        )
        .await
        .unwrap();
        assert_eq!(first.result_json, "{\"ok\":true}");
        let run: (String, String, Option<i64>, String) = sqlx::query_as(
            "SELECT state,meter_snapshot_id,total_satang,actor FROM billing_target_rating_runs \
             WHERE holding_id='h001' AND month='2027-01'",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(
            run,
            (
                "ready".into(),
                "snap-1".into(),
                Some(149_000),
                "owner".into()
            )
        );
        let period: (String, Option<i64>, String) = sqlx::query_as(
            "SELECT state,total_satang,price_id FROM billing_target_rated_periods \
             WHERE holding_id='h001' AND month='2027-01'",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(period, ("ready".into(), Some(149_000), "price-1".into()));
        let version: i32 =
            sqlx::query_scalar("SELECT version FROM billing_accounts WHERE holding_id='h001'")
                .fetch_one(pool.raw())
                .await
                .unwrap();
        assert_eq!(version, 3);
        let replay = run_rate_administrator(
            &pool,
            &owner("h001"),
            &h001,
            &command("target:rate:1", 2, "2027-01"),
            now,
        )
        .await
        .unwrap();
        assert_eq!(replay, first);
        let runs: i64 = sqlx::query_scalar("SELECT count(*) FROM billing_target_rating_runs")
            .fetch_one(pool.raw())
            .await
            .unwrap();
        assert_eq!(runs, 1);

        let held = run_rate_administrator(
            &pool,
            &owner("h001"),
            &h001,
            &command("target:rate:held", 3, "2027-03"),
            now,
        )
        .await
        .unwrap();
        assert_eq!(held.result_json, "{\"ok\":true}");
        let held_period: (String, Option<i64>) = sqlx::query_as(
            "SELECT state,total_satang FROM billing_target_rated_periods \
             WHERE holding_id='h001' AND month='2027-03'",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(held_period, ("held".into(), None));
        let missing: String = sqlx::query_scalar(
            "SELECT missing_json FROM billing_target_rating_runs \
             WHERE holding_id='h001' AND month='2027-03'",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert!(missing.contains("month_not_closed"));
        assert!(missing.contains("meter_snapshot_missing"));

        let platform = BillingActor {
            platform: true,
            role: "platform_admin".into(),
            holding_id: None,
            ..owner("h001")
        };
        let denied = run_rate(
            &pool,
            &platform,
            &h001,
            &command("target:rate:platform", 4, "2027-01"),
            now,
        )
        .await
        .expect_err("rate-target is a Holding-owner command");
        assert_eq!(business(denied).code, "FORBIDDEN");
        let stale = run_rate_administrator(
            &pool,
            &owner("h001"),
            &h001,
            &command("target:rate:stale", 3, "2027-01"),
            now,
        )
        .await
        .expect_err("stale account version conflicts");
        assert_eq!(business(stale).code, "VERSION_CONFLICT");
        let cross = run_rate_administrator(
            &pool,
            &owner("h002"),
            &HoldingId::new("h002").unwrap(),
            &command("target:rate:cross", 1, "2027-01"),
            now,
        )
        .await
        .expect_err("h002 has no assignment");
        assert_eq!(business(cross).code, "TARGET_ASSIGNMENT_REQUIRED");
        let audit: i64 = sqlx::query_scalar("SELECT count(*) FROM billing_audit")
            .fetch_one(pool.raw())
            .await
            .unwrap();
        assert_eq!(audit, 2);
        let receipts: i64 = sqlx::query_scalar("SELECT count(*) FROM billing_receipts")
            .fetch_one(pool.raw())
            .await
            .unwrap();
        assert_eq!(receipts, 2);
    });
}

#[test]
fn rate_target_without_license_entitlement_is_denied_without_run_or_receipt() {
    with_database(|pool| async move {
        migrate(&pool).await;
        sqlx::raw_sql(
            "INSERT INTO holding_bindings(holding_id,slug,display_name,write_binding,read_binding,files_binding,status) VALUES \
             ('h001','acme','Acme','write-h001','read-h001','files-h001','active');\
             INSERT INTO billing_accounts(holding_id,version,customer_id,payment_mode,created_at) VALUES \
             ('h001',2,'customer-1','manual',100);\
             INSERT INTO billing_target_prices\
             (id,effective_month,base_monthly_satang,included_original_bytes,storage_satang_per_gb_month,ai_markup_percent,created_at,created_by,seat_terms_status,included_seats,seat_monthly_satang,storage_allowance_mode,rating_enabled) VALUES \
             ('price-1','2026-12',149000,20000000000,500,10,0,'fixture','defined',0,49900,'per_paid_seat_time',TRUE);\
             INSERT INTO billing_target_assignments\
             (holding_id,effective_month,price_id,mode,service_started_at,assigned_by,reason,created_at) VALUES \
             ('h001','2027-01','price-1','shadow',1798736400000,'fixture','fixture',0);\
             INSERT INTO billing_usage_snapshots\
             (holding_id,month,snapshot_id,refreshed_at,source_count,ai_coverage,storage_coverage,unreconciled_originals,seat_coverage,seat_source_count) VALUES \
             ('h001','2027-01','snap-1',100,0,'measured','measured',0,'measured',0);",
        )
        .execute(pool.raw())
        .await
        .unwrap();
        use erpx_billing_server::public::target_rate_command::RateTarget;
        let owner = BillingActor {
            user_id: UserId::new("owner").unwrap(),
            assignment_id: AssignmentId::new("assignment").unwrap(),
            holding_id: Some(HoldingId::new("h001").unwrap()),
            platform: false,
            role: "holding_owner".into(),
            expires_at: None,
        };
        let command = RateTarget {
            key: key("target:rate:unentitled"),
            expected_version: 2,
            reason: "Rated from reviewed target evidence".into(),
            target_month: "2027-01".into(),
        };
        let denied = run_rate(
            &pool,
            &owner,
            &HoldingId::new("h001").unwrap(),
            &command,
            TimestampMillis::new(1_802_667_600_000),
        )
        .await
        .expect_err("rate-target without a license entitlement is denied");
        assert_eq!(business(denied).code, "LICENSE_REQUIRED");
        assert_eq!(
            count(
                &pool,
                "billing_target_rating_runs",
                "id='rating-target:rate:unentitled'"
            )
            .await,
            0
        );
        assert_eq!(
            count(&pool, "billing_receipts", "id='target:rate:unentitled'").await,
            0
        );
        assert_eq!(
            count(&pool, "billing_accounts", "holding_id='h001' AND version=2").await,
            1
        );
        sqlx::query("UPDATE holding_bindings SET status='suspended' WHERE holding_id='h001'")
            .execute(pool.raw())
            .await
            .unwrap();
        let denied_admin = run_rate_administrator(
            &pool,
            &owner,
            &HoldingId::new("h001").unwrap(),
            &RateTarget {
                key: key("target:rate:unentitled-admin"),
                expected_version: 2,
                reason: "Rated from reviewed target evidence".into(),
                target_month: "2027-01".into(),
            },
            TimestampMillis::new(1_802_667_600_000),
        )
        .await
        .expect_err("rate-target with suspended holding entitlement is denied");
        assert_eq!(business(denied_admin).code, "LICENSE_REQUIRED");
        assert_eq!(
            count(
                &pool,
                "billing_target_rating_runs",
                "id='rating-target:rate:unentitled-admin'"
            )
            .await,
            0
        );
        assert_eq!(
            count(&pool, "billing_receipts", "id='target:rate:unentitled-admin'").await,
            0
        );
        assert_eq!(
            count(&pool, "billing_accounts", "holding_id='h001' AND version=2").await,
            1
        );
    });
}

#[test]
fn approve_target_rollout_uses_completed_shadow_months_storage_cap_and_records_audit() {
    with_database(|pool| async move {
        migrate(&pool).await;
        sqlx::raw_sql(
            "INSERT INTO holding_bindings(holding_id,slug,display_name,write_binding,read_binding,files_binding,status) VALUES \
             ('h001','acme','Acme','write-h001','read-h001','files-h001','active'),\
             ('h002','northstar','Northstar','write-h002','read-h002','files-h002','active');\
             INSERT INTO billing_accounts(holding_id,version,customer_id,payment_mode,created_at) VALUES \
             ('h001',2,'customer-1','manual',100),\
             ('h002',1,'customer-2','manual',100);\
             INSERT INTO billing_evidence\
             (id,holding_id,filename,mime,size,sha256,actor,created_at,object_key,detected_mime,source_state,scanned_at,scanner_definition_at) VALUES \
             ('evidence-h1','h001','cost.pdf','application/pdf',10,repeat('a',64),'fixture',100,'h001/evidence-h1','application/pdf','available',100,100);\
             INSERT INTO billing_target_assignments\
             (holding_id,effective_month,price_id,mode,service_started_at,assigned_by,reason,created_at) VALUES \
             ('h001','2026-12','holding-usage-2026-12-v3','shadow',1794700800000,'fixture','fixture',100);\
             INSERT INTO billing_usage_snapshots(holding_id,month,snapshot_id,refreshed_at) VALUES \
             ('h001','2026-09','snap-2026-09',100),('h001','2026-10','snap-2026-10',100);\
             INSERT INTO billing_target_rated_periods\
             (holding_id,month,price_id,assignment_month,mode,meter_snapshot_id,service_start,service_end,state,missing_json,lines_json,total_satang,rated_at) VALUES \
             ('h001','2026-09','holding-usage-2026-12-v3','2026-12','shadow','snap-2026-09',100,200,'ready','[]','[{\"kind\":\"ai\",\"sourceKey\":\"ai-1\",\"fundingSource\":\"erpx\",\"amountSatang\":22000,\"verifiedProviderCostSatang\":20000}]',1000000,100),\
             ('h001','2026-10','holding-usage-2026-12-v3','2026-12','shadow','snap-2026-10',100,200,'ready','[]','[{\"kind\":\"ai\",\"sourceKey\":\"ai-1\",\"fundingSource\":\"erpx\",\"amountSatang\":22000,\"verifiedProviderCostSatang\":20000}]',1000000,100);\
             INSERT INTO billing_target_operating_costs\
             (holding_id,month,category,amount_satang,evidence_id,verified_by,verified_at) VALUES \
             ('h001','2026-09','infrastructure',25000,'evidence-h1','fixture',100),\
             ('h001','2026-09','backup',25000,'evidence-h1','fixture',100),\
             ('h001','2026-09','stripe',25000,'evidence-h1','fixture',100),\
             ('h001','2026-09','support',25000,'evidence-h1','fixture',100),\
             ('h001','2026-10','infrastructure',25000,'evidence-h1','fixture',100),\
             ('h001','2026-10','backup',25000,'evidence-h1','fixture',100),\
             ('h001','2026-10','stripe',25000,'evidence-h1','fixture',100),\
             ('h001','2026-10','support',25000,'evidence-h1','fixture',100);\
             INSERT INTO billing_target_capacity_reviews\
             (holding_id,effective_month,projected_original_bytes,primary_available_bytes,backup_available_bytes,reserved_bytes,company_limit_bytes,evidence_id,approved_by,reason,approved_at) VALUES \
             ('h001','2026-12',10000000000,30000000000,30000000000,1000000000,25000000000,'evidence-h1','fixture','fixture',100);",
        )
        .execute(pool.raw())
        .await
        .unwrap();
        use erpx_billing_server::public::target_evidence_command::{
            ApproveTargetRollout, BillingTargetEvidenceCommand,
        };
        let now = TimestampMillis::new(1_794_700_800_000);
        let owner = |holding: &str| BillingActor {
            user_id: UserId::new("owner").unwrap(),
            assignment_id: AssignmentId::new("assignment").unwrap(),
            holding_id: Some(HoldingId::new(holding).unwrap()),
            platform: false,
            role: "holding_owner".into(),
            expires_at: None,
        };
        let rollout = |key_value: &str, version: i64, month: &str| {
            BillingTargetEvidenceCommand::Rollout(ApproveTargetRollout {
                key: key(key_value),
                expected_version: version,
                reason: "Approved rollout after two completed shadow cycles".into(),
                target_month: month.into(),
                minimum_margin_bps: 5_000,
            })
        };
        let h001 = HoldingId::new("h001").unwrap();
        let low_storage = run_evidence_with_storage(
            &pool,
            &owner("h001"),
            &h001,
            &rollout("target:rollout:low", 2, "2026-12"),
            now,
            1_000_000_000,
        )
        .await
        .expect_err("the trusted Beta storage cap must cover the included allowance");
        assert_eq!(business(low_storage).code, "ROLLOUT_EVIDENCE_INCOMPLETE");
        let approvals: i64 =
            sqlx::query_scalar("SELECT count(*) FROM billing_target_rollout_approvals")
                .fetch_one(pool.raw())
                .await
                .unwrap();
        assert_eq!(approvals, 0);
        let first = run_evidence(
            &pool,
            &owner("h001"),
            &h001,
            &rollout("target:rollout:1", 2, "2026-12"),
            now,
        )
        .await
        .unwrap();
        assert_eq!(first.result_json, "{\"ok\":true}");
        let row: (String, String, i32, String) = sqlx::query_as(
            "SELECT shadow_month_1,shadow_month_2,minimum_margin_bps,approved_by \
             FROM billing_target_rollout_approvals WHERE holding_id='h001' AND effective_month='2026-12'",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(
            row,
            ("2026-09".into(), "2026-10".into(), 5_000, "owner".into())
        );
        let version: i32 =
            sqlx::query_scalar("SELECT version FROM billing_accounts WHERE holding_id='h001'")
                .fetch_one(pool.raw())
                .await
                .unwrap();
        assert_eq!(version, 3);
        let replay = run_evidence(
            &pool,
            &owner("h001"),
            &h001,
            &rollout("target:rollout:1", 2, "2026-12"),
            now,
        )
        .await
        .unwrap();
        assert_eq!(replay, first);
        let duplicate = run_evidence(
            &pool,
            &owner("h001"),
            &h001,
            &rollout("target:rollout:2", 3, "2026-12"),
            now,
        )
        .await
        .expect_err("an approved rollout is immutable");
        assert_eq!(business(duplicate).code, "ROLLOUT_ALREADY_APPROVED");
        let h002 = HoldingId::new("h002").unwrap();
        let incomplete = run_evidence(
            &pool,
            &owner("h002"),
            &h002,
            &rollout("target:rollout:incomplete", 1, "2026-12"),
            now,
        )
        .await
        .expect_err("two completed shadow cycles are required");
        assert_eq!(business(incomplete).code, "ROLLOUT_EVIDENCE_INCOMPLETE");
        let current = run_evidence(
            &pool,
            &owner("h002"),
            &h002,
            &rollout("target:rollout:current", 1, "2026-11"),
            now,
        )
        .await
        .expect_err("the effective month must be in the future");
        assert_eq!(business(current).code, "FUTURE_MONTH_REQUIRED");
        let platform = BillingActor {
            platform: true,
            role: "platform_admin".into(),
            holding_id: None,
            ..owner("h001")
        };
        let denied = run_evidence(
            &pool,
            &platform,
            &h001,
            &rollout("target:rollout:platform", 3, "2026-12"),
            now,
        )
        .await
        .expect_err("target rollout is a Holding-owner command");
        assert_eq!(business(denied).code, "FORBIDDEN");
        let stale = run_evidence(
            &pool,
            &owner("h001"),
            &h001,
            &rollout("target:rollout:stale", 2, "2026-12"),
            now,
        )
        .await
        .expect_err("stale account version conflicts");
        assert_eq!(business(stale).code, "VERSION_CONFLICT");
        let audit: i64 = sqlx::query_scalar("SELECT count(*) FROM billing_audit")
            .fetch_one(pool.raw())
            .await
            .unwrap();
        assert_eq!(audit, 1);
        let receipts: i64 = sqlx::query_scalar("SELECT count(*) FROM billing_receipts")
            .fetch_one(pool.raw())
            .await
            .unwrap();
        assert_eq!(receipts, 1);
    });
}

#[test]
fn retry_requeues_exactly_one_owned_job_or_legacy_event_and_replays_receipt() {
    with_database(|pool| async move {
        setup(&pool).await;
        use erpx_billing_server::public::retry_job::{RetryJob, execute_retry_job};
        let owner = |holding: &str| BillingActor {
            user_id: UserId::new("owner").unwrap(),
            assignment_id: AssignmentId::new("assignment").unwrap(),
            holding_id: Some(HoldingId::new(holding).unwrap()),
            platform: false,
            role: "holding_owner".into(),
            expires_at: None,
        };
        let retry = |command_key: &str, job_id: &str| RetryJob {
            key: key(command_key),
            reason: "Retry the reviewed Billing job".into(),
            job_id: RecordId::new(job_id).unwrap(),
        };
        async fn run(
            pool: &DatabasePool,
            actor: &BillingActor,
            target: &HoldingId,
            command: &RetryJob,
        ) -> Result<
            erpx_billing_server::public::cost::CommandReceipt,
            PgTransactionError<BusinessError>,
        > {
            let pool = pool.clone();
            let actor = actor.clone();
            let target = target.clone();
            let command = command.clone();
            PgUnitOfWork::new(pool)
                .run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                    let actor = actor.clone();
                    let target = target.clone();
                    let command = command.clone();
                    Box::pin(async move {
                        execute_retry_job(connection, &actor, &target, &command, NOW).await
                    })
                })
                .await
        }
        let h001 = HoldingId::new("h001").unwrap();
        let first = run(
            &pool,
            &owner("h001"),
            &h001,
            &retry("billing:retry:1", "job-1"),
        )
        .await
        .unwrap();
        assert_eq!(first.result_json, "{\"ok\":true}");
        assert_eq!(
            sqlx::query_as::<_, (String, Option<String>)>(
                "SELECT state,last_error FROM billing_jobs WHERE id='job-1'",
            )
            .fetch_one(pool.raw())
            .await
            .unwrap(),
            ("pending".into(), None)
        );
        assert_eq!(
            sqlx::query_scalar::<_, i64>(
                "SELECT version::bigint FROM billing_accounts WHERE holding_id='h001'",
            )
            .fetch_one(pool.raw())
            .await
            .unwrap(),
            5
        );
        assert_eq!(
            sqlx::query_scalar::<_, i64>("SELECT count(*) FROM billing_audit")
                .fetch_one(pool.raw())
                .await
                .unwrap(),
            3
        );
        assert_eq!(
            sqlx::query_scalar::<_, i64>("SELECT count(*) FROM billing_receipts")
                .fetch_one(pool.raw())
                .await
                .unwrap(),
            1
        );
        let replay = run(
            &pool,
            &owner("h001"),
            &h001,
            &retry("billing:retry:1", "job-1"),
        )
        .await
        .unwrap();
        assert_eq!(replay, first);
        assert_eq!(
            sqlx::query_scalar::<_, i64>(
                "SELECT version::bigint FROM billing_accounts WHERE holding_id='h001'",
            )
            .fetch_one(pool.raw())
            .await
            .unwrap(),
            5
        );
        let foreign = run(
            &pool,
            &owner("h001"),
            &h001,
            &retry("billing:retry:foreign", "job-foreign"),
        )
        .await
        .expect_err("foreign job is not owned by h001");
        assert_eq!(business(foreign).code, "JOB_MISSING");
        sqlx::query(
            "UPDATE billing_jobs SET last_error='IDEMPOTENCY_WINDOW_EXPIRED' WHERE id='job-1'",
        )
        .execute(pool.raw())
        .await
        .unwrap();
        let ambiguous = run(
            &pool,
            &owner("h001"),
            &h001,
            &retry("billing:retry:ambiguous", "job-1"),
        )
        .await
        .expect_err("ambiguous Stripe job must not be retried");
        assert_eq!(business(ambiguous).code, "MANUAL_RECONCILIATION_REQUIRED");
        sqlx::query("UPDATE billing_jobs SET last_error=NULL WHERE id='job-1'")
            .execute(pool.raw())
            .await
            .unwrap();
        let legacy = run(
            &pool,
            &owner("h001"),
            &h001,
            &retry("billing:retry:inbox", "inbox-1"),
        )
        .await
        .unwrap();
        assert_eq!(legacy.result_json, "{\"ok\":true}");
        assert_eq!(
            sqlx::query_scalar::<_, i64>("SELECT next_at FROM stripe_inbox WHERE id='inbox-1'")
                .fetch_one(pool.raw())
                .await
                .unwrap(),
            NOW.get()
        );
        let foreign_event = run(
            &pool,
            &owner("h001"),
            &h001,
            &retry("billing:retry:inbox-foreign", "inbox-foreign"),
        )
        .await
        .expect_err("foreign inbox event is not owned by h001");
        assert_eq!(business(foreign_event).code, "JOB_MISSING");
    });
}

async fn migrate_holding(pool: &DatabasePool) {
    let root =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../migrations/postgres");
    let files = load_migrations(root, MigrationTrack::HoldingWrite)
        .await
        .unwrap();
    migrate_database(pool, MigrationTrack::HoldingWrite, &files)
        .await
        .unwrap();
}

async fn rejected(pool: &DatabasePool, sql: &'static str) -> String {
    let error = sqlx::raw_sql(sql).execute(pool.raw()).await.unwrap_err();
    let database = error.as_database_error().expect("database rejection");
    assert_eq!(database.code().as_deref(), Some("23514"));
    database.constraint().unwrap_or_default().to_owned()
}

#[test]
fn control_local_meter_persists_and_rejects_bogus_funding_pricing_cost() {
    with_database(|pool| async move {
        migrate(&pool).await;
        sqlx::raw_sql(
            "INSERT INTO holding_bindings\
             (holding_id,slug,display_name,write_binding,read_binding,files_binding,status) VALUES \
             ('h001','acme','Acme','write-h001','read-h001','files-h001','active');\
             INSERT INTO billing_usage_snapshots(holding_id,month,snapshot_id,refreshed_at) VALUES \
             ('h001','2026-10','snap-local',1);\
             INSERT INTO billing_usage_meters\
             (holding_id,month,source_key,company_id,company_name,meter_kind,funding_source,pricing_status,quantity,cost_status,snapshot_id) VALUES \
             ('h001','2026-10',repeat('a',64),'company','Acme','ai','local','local',0,'not_applicable','snap-local');",
        )
        .execute(pool.raw())
        .await
        .unwrap();
        let row = sqlx::query(
            "SELECT funding_source,pricing_status,cost_status,quantity FROM billing_usage_meters WHERE holding_id='h001' AND month='2026-10'",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(row.get::<String, _>("funding_source"), "local");
        assert_eq!(row.get::<String, _>("pricing_status"), "local");
        assert_eq!(row.get::<String, _>("cost_status"), "not_applicable");
        assert_eq!(row.get::<i64, _>("quantity"), 0);
        assert_eq!(
            rejected(
                &pool,
                "INSERT INTO billing_usage_meters\
                 (holding_id,month,source_key,company_id,company_name,meter_kind,funding_source,pricing_status,quantity,cost_status,snapshot_id) VALUES \
                 ('h001','2026-10',repeat('b',64),'company','Acme','ai','bogus','local',0,'not_applicable','snap-local')",
            )
            .await,
            "billing_usage_meters_funding_source_check"
        );
        assert_eq!(
            rejected(
                &pool,
                "INSERT INTO billing_usage_meters\
                 (holding_id,month,source_key,company_id,company_name,meter_kind,funding_source,pricing_status,quantity,cost_status,snapshot_id) VALUES \
                 ('h001','2026-10',repeat('c',64),'company','Acme','ai','local','bogus',0,'not_applicable','snap-local')",
            )
            .await,
            "billing_usage_meters_pricing_status_check"
        );
        assert_eq!(
            rejected(
                &pool,
                "INSERT INTO billing_usage_meters\
                 (holding_id,month,source_key,company_id,company_name,meter_kind,funding_source,pricing_status,quantity,cost_status,snapshot_id) VALUES \
                 ('h001','2026-10',repeat('d',64),'company','Acme','ai','local','local',0,'bogus','snap-local')",
            )
            .await,
            "billing_usage_meters_cost_status_check"
        );
        assert_eq!(
            count(&pool, "billing_usage_meters", "holding_id='h001'").await,
            1
        );
    });
}

#[test]
fn holding_local_funding_preset_and_draft_persist_and_reject_bogus() {
    with_database(|pool| async move {
        migrate_holding(&pool).await;
        sqlx::raw_sql(
            "INSERT INTO organization_nodes(id,kind,slug,display_name,company_id) VALUES \
             ('company','company','company','Test Company','company');\
             INSERT INTO ai_provider_usage\
             (id,company_id,connection_id,model,feature,status,created_at,branch_id,funding_source) VALUES \
             ('usage-local','company',NULL,'local-model','menu-generation','succeeded',1,NULL,'local');\
             INSERT INTO ai_gateway_requests\
             (id,usage_id,holding_id,company_id,branch_id,connection_id,funding_source,provider,model,feature,status,created_at,completed_at) VALUES \
             ('request-local','usage-local','h001','company',NULL,NULL,'local','local','local-model','menu-generation','succeeded',1,2);\
             INSERT INTO ai_connections(id,company_id,name,created_by,created_at,updated_at) VALUES \
             ('connection-local','company','Local','tester',1,1);\
             INSERT INTO ai_connection_revisions\
             (connection_id,revision,base_url,auth_mode,text_model,created_by,created_at,provider_preset) VALUES \
             ('connection-local',1,'local.invalid','none','local-model','tester',1,'local');\
             INSERT INTO supplementary_menu_generation_drafts\
             (company_id,menu_id,draft_version,definition_json,provenance_json,snapshot_id,funding,provider,model,created_at) VALUES \
             ('company','menu-1',1,'{}'::jsonb,'{}'::jsonb,'snap-local','local','local','local-model',1);",
        )
        .execute(pool.raw())
        .await
        .unwrap();
        let usage: String = sqlx::query_scalar(
            "SELECT funding_source FROM ai_provider_usage WHERE id='usage-local'",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(usage, "local");
        let request: String = sqlx::query_scalar(
            "SELECT funding_source FROM ai_gateway_requests WHERE id='request-local'",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(request, "local");
        let preset: String = sqlx::query_scalar(
            "SELECT provider_preset FROM ai_connection_revisions WHERE connection_id='connection-local' AND revision=1",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(preset, "local");
        let draft: String = sqlx::query_scalar(
            "SELECT funding FROM supplementary_menu_generation_drafts WHERE company_id='company' AND menu_id='menu-1'",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(draft, "local");
        assert_eq!(
            rejected(
                &pool,
                "INSERT INTO ai_provider_usage\
                 (id,company_id,connection_id,model,feature,status,created_at,branch_id,funding_source) VALUES \
                 ('usage-bogus','company',NULL,'local-model','menu-generation','succeeded',1,NULL,'bogus')",
            )
            .await,
            "ai_provider_usage_funding_source_check"
        );
        assert_eq!(
            rejected(
                &pool,
                "INSERT INTO ai_gateway_requests\
                 (id,usage_id,holding_id,company_id,branch_id,connection_id,funding_source,provider,model,feature,status,created_at,completed_at) VALUES \
                 ('request-bogus','usage-local','h001','company',NULL,NULL,'bogus','local','local-model','menu-generation','succeeded',1,2)",
            )
            .await,
            "ai_gateway_requests_funding_source_check"
        );
        assert_eq!(
            rejected(
                &pool,
                "INSERT INTO ai_connection_revisions\
                 (connection_id,revision,base_url,auth_mode,text_model,created_by,created_at,provider_preset) VALUES \
                 ('connection-local',2,'local.invalid','none','local-model','tester',1,'bogus')",
            )
            .await,
            "ai_connection_revisions_provider_preset_check"
        );
        assert_eq!(
            rejected(
                &pool,
                "INSERT INTO supplementary_menu_generation_drafts\
                 (company_id,menu_id,draft_version,definition_json,provenance_json,snapshot_id,funding,provider,model,created_at) VALUES \
                 ('company','menu-1',2,'{}'::jsonb,'{}'::jsonb,'snap-local','bogus','local','local-model',1)",
            )
            .await,
            "supplementary_menu_generation_drafts_funding_check"
        );
    });
}

#[test]
fn sandbox_simulated_charge_persists_and_audit_roundtrips_without_invoice() {
    with_database(|pool| async move {
        setup(&pool).await;
        let mut command = record("billing-sandbox-0001", 4);
        if let BillingCostCommand::Record(record) = &mut command {
            record.reason = "Record the sandbox fixture charge".into();
            record.category = "provider_ai".into();
            record.amount_satang = 7_500;
            record.note = "  Sandbox fixture charge  ".into();
            record.simulated = true;
            record.evidence_id = None;
        }
        let receipt = PgUnitOfWork::new(pool.clone())
            .run::<_, BusinessError, _>(TransactionOptions::default(), |connection| {
                let command = command.clone();
                Box::pin(async move {
                    let mut repository = PgBillingCostCommand::new(connection);
                    execute_cost_command(&actor(), &target(), &command, &mut repository, NOW).await
                })
            })
            .await
            .unwrap();
        assert_eq!(receipt.result_json, "{\"ok\":true}");
        let cost = sqlx::query(
            "SELECT period_id,category,amount_satang,service_start,service_end,note,simulated,evidence_id,invoice_id,original_invoice_id,created_at FROM billing_costs WHERE id='billing-cost-billing-sandbox-0001'",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(cost.get::<String, _>("period_id"), "period-10");
        assert_eq!(cost.get::<String, _>("category"), "provider_ai");
        assert_eq!(cost.get::<i64, _>("amount_satang"), 7_500);
        assert_eq!(cost.get::<i64, _>("service_start"), PERIOD_START);
        assert_eq!(cost.get::<i64, _>("service_end"), PERIOD_END);
        assert_eq!(cost.get::<String, _>("note"), "Sandbox fixture charge");
        assert!(cost.get::<bool, _>("simulated"));
        assert_eq!(cost.get::<Option<String>, _>("evidence_id"), None);
        assert_eq!(cost.get::<Option<String>, _>("invoice_id"), None);
        assert_eq!(cost.get::<Option<String>, _>("original_invoice_id"), None);
        assert_eq!(cost.get::<i64, _>("created_at"), NOW.get());
        let audit = sqlx::query(
            "SELECT holding_id,actor,action,reason,details_json,created_at FROM billing_audit WHERE id='billing-audit-billing-sandbox-0001'",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(audit.get::<String, _>("holding_id"), "h001");
        assert_eq!(audit.get::<String, _>("actor"), "admin");
        assert_eq!(audit.get::<String, _>("action"), "cost");
        assert_eq!(
            audit.get::<String, _>("reason"),
            "Record the sandbox fixture charge"
        );
        assert_eq!(audit.get::<i64, _>("created_at"), NOW.get());
        let details: serde_json::Value =
            serde_json::from_str(&audit.get::<String, _>("details_json")).unwrap();
        assert_eq!(details["version"], 4);
        assert_eq!(details["reason"], "Record the sandbox fixture charge");
        assert_eq!(details["periodId"], "period-10");
        assert_eq!(details["costId"], serde_json::Value::Null);
        assert_eq!(details["category"], "provider_ai");
        assert_eq!(details["amountSatang"], 7_500);
        assert_eq!(details["serviceStart"], PERIOD_START);
        assert_eq!(details["serviceEnd"], PERIOD_END);
        assert_eq!(details["note"], "Sandbox fixture charge");
        assert_eq!(details["simulated"], true);
        assert_eq!(details["evidenceId"], serde_json::Value::Null);
        assert_eq!(details["originalInvoiceId"], serde_json::Value::Null);
        assert_eq!(
            count(&pool, "billing_accounts", "holding_id='h001' AND version=5").await,
            1
        );
        assert_eq!(
            count(&pool, "billing_receipts", "id='billing-sandbox-0001'").await,
            1
        );
        assert_eq!(
            count(
                &pool,
                "billing_periods",
                "id='period-10' AND costs_complete=FALSE"
            )
            .await,
            1
        );
        assert_eq!(
            count(&pool, "billing_invoices", "holding_id='h001'").await,
            1
        );
        assert_eq!(count(&pool, "billing_jobs", "holding_id='h001'").await, 1);
        PgUnitOfWork::new(pool.clone())
            .run::<_, BusinessError, _>(TransactionOptions::default(), |connection| {
                Box::pin(async move {
                    let mut repository = PgBillingWorkspace::new(connection);
                    let workspace = billing_workspace(&actor(), &target(), &mut repository, NOW)
                        .await
                        .unwrap();
                    assert!(workspace.sandbox);
                    let cost = workspace
                        .costs
                        .iter()
                        .find(|cost| cost.id == "billing-cost-billing-sandbox-0001")
                        .expect("sandbox cost reads back in the workspace");
                    assert_eq!(cost.period_id, "period-10");
                    assert_eq!(cost.category, "provider_ai");
                    assert_eq!(cost.amount_satang, 7_500);
                    assert_eq!(cost.service_start, PERIOD_START);
                    assert_eq!(cost.service_end, PERIOD_END);
                    assert_eq!(cost.note, "Sandbox fixture charge");
                    assert!(cost.simulated);
                    assert_eq!(cost.evidence_id, None);
                    assert_eq!(cost.invoice_id, None);
                    assert_eq!(cost.original_invoice_id, None);
                    let audit = workspace
                        .audit
                        .iter()
                        .find(|audit| audit.id == "billing-audit-billing-sandbox-0001")
                        .expect("sandbox audit reads back in the workspace");
                    assert_eq!(audit.actor, "admin");
                    assert_eq!(audit.action, "cost");
                    assert_eq!(audit.reason, "Record the sandbox fixture charge");
                    assert_eq!(audit.created_at, NOW.get());
                    assert_eq!(workspace.invoices.len(), 1);
                    assert_eq!(workspace.invoices[0].id, "invoice-1");
                    Ok(())
                })
            })
            .await
            .unwrap();
        let replay = PgUnitOfWork::new(pool.clone())
            .run::<_, BusinessError, _>(TransactionOptions::default(), |connection| {
                let command = command.clone();
                Box::pin(async move {
                    let mut repository = PgBillingCostCommand::new(connection);
                    execute_cost_command(&actor(), &target(), &command, &mut repository, NOW).await
                })
            })
            .await
            .unwrap();
        assert_eq!(replay.result_json, receipt.result_json);
        assert_eq!(count(&pool, "billing_costs", "holding_id='h001'").await, 2);
        assert_eq!(
            count(
                &pool,
                "billing_audit",
                "id='billing-audit-billing-sandbox-0001'"
            )
            .await,
            1
        );
        assert_eq!(
            count(&pool, "billing_accounts", "holding_id='h001' AND version=5").await,
            1
        );
    });
}
#[test]
fn revise_plan_rejects_stale_revision_and_replays_receipt_without_duplicate_effects() {
    with_database(|pool| async move {
        setup(&pool).await;
        let conflict = revise_plan("billing:revise-plan:pg-conflict", 99);
        let error = run_revise(&pool, &actor(), &target(), &conflict, NOW)
            .await
            .unwrap_err();
        assert_eq!(business(error).code, "PLAN_VERSION_CONFLICT");
        assert_eq!(
            count(&pool, "billing_plans", "id='standard' AND revision=2").await,
            0
        );
        assert_eq!(
            count(&pool, "billing_accounts", "holding_id='h001' AND version=4").await,
            1
        );
        assert_eq!(
            count(
                &pool,
                "billing_receipts",
                "id='billing:revise-plan:pg-conflict'"
            )
            .await,
            0
        );
        assert_eq!(
            count(
                &pool,
                "billing_audit",
                "holding_id='h001' AND action='revise-plan'"
            )
            .await,
            0
        );

        let command = revise_plan("billing:revise-plan:pg-ok", 1);
        let receipt = run_revise(&pool, &actor(), &target(), &command, NOW)
            .await
            .unwrap();
        assert_eq!(receipt.result_json, "{\"ok\":true}");
        assert_eq!(
            count(
                &pool,
                "billing_plans",
                "id='standard' AND revision=2 AND name='Standard Support' AND support_satang=51000"
            )
            .await,
            1
        );
        assert_eq!(
            count(&pool, "billing_accounts", "holding_id='h001' AND version=5").await,
            1
        );
        assert_eq!(
            count(
                &pool,
                "billing_audit",
                "holding_id='h001' AND action='revise-plan'"
            )
            .await,
            1
        );
        assert_eq!(
            count(&pool, "billing_receipts", "id='billing:revise-plan:pg-ok'").await,
            1
        );

        let replay = run_revise(&pool, &actor(), &target(), &command, NOW)
            .await
            .unwrap();
        assert_eq!(replay.digest, receipt.digest);
        assert_eq!(replay.result_json, receipt.result_json);
        assert_eq!(
            count(&pool, "billing_plans", "id='standard' AND revision=2").await,
            1
        );
        assert_eq!(
            count(&pool, "billing_accounts", "holding_id='h001' AND version=5").await,
            1
        );
        assert_eq!(
            count(
                &pool,
                "billing_audit",
                "holding_id='h001' AND action='revise-plan'"
            )
            .await,
            1
        );

        let mut changed = revise_plan("billing:revise-plan:pg-ok", 1);
        changed.support_satang = Some(52_000);
        let error = run_revise(&pool, &actor(), &target(), &changed, NOW)
            .await
            .unwrap_err();
        assert_eq!(business(error).code, "KEY_CONFLICT");
        assert_eq!(
            count(
                &pool,
                "billing_plans",
                "id='standard' AND revision=2 AND support_satang=51000"
            )
            .await,
            1
        );
        assert_eq!(
            count(
                &pool,
                "billing_plans",
                "id='standard' AND revision=2 AND support_satang=52000"
            )
            .await,
            0
        );
        assert_eq!(
            count(&pool, "billing_accounts", "holding_id='h001' AND version=5").await,
            1
        );
        assert_eq!(
            count(
                &pool,
                "billing_audit",
                "holding_id='h001' AND action='revise-plan'"
            )
            .await,
            1
        );
        assert_eq!(
            count(&pool, "billing_receipts", "id='billing:revise-plan:pg-ok'").await,
            1
        );

        let owner = BillingActor {
            user_id: UserId::new("owner").unwrap(),
            assignment_id: AssignmentId::new("assignment").unwrap(),
            holding_id: Some(target()),
            platform: false,
            role: "holding_owner".into(),
            expires_at: None,
        };
        let forbidden = revise_plan("billing:revise-plan:pg-forbidden", 2);
        let error = run_revise(&pool, &owner, &target(), &forbidden, NOW)
            .await
            .unwrap_err();
        assert_eq!(business(error).code, "FORBIDDEN");
        assert_eq!(
            count(&pool, "billing_plans", "id='standard' AND revision=2").await,
            1
        );
        assert_eq!(
            count(&pool, "billing_plans", "id='standard' AND revision=3").await,
            0
        );
        assert_eq!(
            count(&pool, "billing_accounts", "holding_id='h001' AND version=5").await,
            1
        );
        assert_eq!(
            count(
                &pool,
                "billing_audit",
                "holding_id='h001' AND action='revise-plan'"
            )
            .await,
            1
        );
        assert_eq!(
            count(
                &pool,
                "billing_receipts",
                "id='billing:revise-plan:pg-forbidden'"
            )
            .await,
            0
        );
        assert_eq!(
            count(&pool, "billing_receipts", "id='billing:revise-plan:pg-ok'").await,
            1
        );

        let expired = BillingActor {
            expires_at: Some(NOW.get() - 1),
            ..actor()
        };
        let expired_command = revise_plan("billing:revise-plan:pg-expired", 2);
        let error = run_revise(&pool, &expired, &target(), &expired_command, NOW)
            .await
            .unwrap_err();
        assert_eq!(business(error).code, "WORK_CONTEXT_CHANGED");
        assert_eq!(
            count(&pool, "billing_plans", "id='standard' AND revision=2").await,
            1
        );
        assert_eq!(
            count(&pool, "billing_plans", "id='standard' AND revision=3").await,
            0
        );
        assert_eq!(
            count(&pool, "billing_accounts", "holding_id='h001' AND version=5").await,
            1
        );
        assert_eq!(
            count(
                &pool,
                "billing_audit",
                "holding_id='h001' AND action='revise-plan'"
            )
            .await,
            1
        );
        assert_eq!(
            count(
                &pool,
                "billing_receipts",
                "id='billing:revise-plan:pg-expired'"
            )
            .await,
            0
        );
        assert_eq!(
            count(&pool, "billing_receipts", "id='billing:revise-plan:pg-ok'").await,
            1
        );

        let not_customer = revise_plan("billing:revise-plan:pg-h003", 2);
        let error = run_revise(
            &pool,
            &actor(),
            &HoldingId::new("h003").unwrap(),
            &not_customer,
            NOW,
        )
        .await
        .unwrap_err();
        assert_eq!(business(error).code, "ERPX_NOT_CUSTOMER");
        assert_eq!(
            count(&pool, "billing_plans", "id='standard' AND revision=2").await,
            1
        );
        assert_eq!(
            count(&pool, "billing_plans", "id='standard' AND revision=3").await,
            0
        );
        assert_eq!(
            count(&pool, "billing_accounts", "holding_id='h001' AND version=5").await,
            1
        );
        assert_eq!(
            count(&pool, "billing_accounts", "holding_id='h003'").await,
            0
        );
        assert_eq!(
            count(
                &pool,
                "billing_audit",
                "holding_id='h001' AND action='revise-plan'"
            )
            .await,
            1
        );
        assert_eq!(
            count(
                &pool,
                "billing_audit",
                "holding_id='h003' AND action='revise-plan'"
            )
            .await,
            0
        );
        assert_eq!(
            count(
                &pool,
                "billing_receipts",
                "id='billing:revise-plan:pg-h003'"
            )
            .await,
            0
        );
        assert_eq!(
            count(&pool, "billing_receipts", "id='billing:revise-plan:pg-ok'").await,
            1
        );
    });
}
