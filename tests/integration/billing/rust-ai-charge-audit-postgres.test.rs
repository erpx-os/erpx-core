#[allow(dead_code)]
#[path = "../../support/rust-postgres.rs"]
mod fixture;
use erpx_billing_server::public::cost::{
    BillingCostCommand, CommandReceipt, PgBillingCostCommand, RecordCost, execute_cost_command,
};
use erpx_billing_server::public::workspace::{
    BillingActor, BillingWorkspace, PgBillingWorkspace, billing_workspace,
};
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, MigrationTrack, PgTransactionError, PgUnitOfWork, TransactionOptions,
    load_migrations, migrate_database,
};
use erpx_platform_shared_server::public::{
    AssignmentId, BusinessError, CommandKey, HoldingId, RecordId, TimestampMillis, UserId,
};
use sqlx::{AssertSqlSafe, Row};

const NOW: TimestampMillis = TimestampMillis::new(1_800_000_000_000);
const PERIOD_START: i64 = 1_778_000_000_000;
const PERIOD_END: i64 = 1_780_000_000_000;
const CHARGE_KEY: &str = "ai-charge-key-0001";
const CHARGE_COST_ID: &str = "billing-cost-ai-charge-key-0001";
const CHARGE_AUDIT_ID: &str = "billing-audit-ai-charge-key-0001";

fn business(error: PgTransactionError<BusinessError>) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        other => panic!("expected an owner business failure, got {other:?}"),
    }
}

fn target() -> HoldingId {
    HoldingId::new("h001").unwrap()
}

fn foreign() -> HoldingId {
    HoldingId::new("h002").unwrap()
}

fn admin() -> BillingActor {
    BillingActor {
        user_id: UserId::new("admin").unwrap(),
        assignment_id: AssignmentId::new("assignment").unwrap(),
        holding_id: None,
        platform: true,
        role: "platform_admin".into(),
        expires_at: None,
    }
}

fn auditor() -> BillingActor {
    BillingActor {
        role: "platform_auditor".into(),
        ..admin()
    }
}

fn owner(holding: &HoldingId) -> BillingActor {
    BillingActor {
        holding_id: Some(holding.clone()),
        platform: false,
        role: "holding_owner".into(),
        ..admin()
    }
}

fn expired() -> BillingActor {
    BillingActor {
        expires_at: Some(NOW.get() - 1),
        ..admin()
    }
}

fn key(value: &str) -> CommandKey {
    CommandKey::new(value).unwrap()
}

fn charge(key_value: &str, expected_version: i64) -> BillingCostCommand {
    BillingCostCommand::Record(RecordCost {
        key: key(key_value),
        expected_version,
        reason: "Charge verified AI provider usage".into(),
        period_id: RecordId::new("period-10").unwrap(),
        cost_id: None,
        category: "provider_ai".into(),
        amount_satang: 18_750,
        service_start: PERIOD_START,
        service_end: PERIOD_END,
        note: "  Verified AI provider charge  ".into(),
        simulated: false,
        evidence_id: Some(RecordId::new("evidence-1").unwrap()),
        original_invoice_id: None,
    })
}

async fn run_cost(
    pool: &DatabasePool,
    actor: &BillingActor,
    target: &HoldingId,
    command: &BillingCostCommand,
) -> Result<CommandReceipt, PgTransactionError<BusinessError>> {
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
                let mut repository = PgBillingCostCommand::new(connection);
                execute_cost_command(&actor, &target, &command, &mut repository, NOW).await
            })
        })
        .await
}

async fn read_workspace(
    pool: &DatabasePool,
    actor: &BillingActor,
    target: &HoldingId,
) -> Result<BillingWorkspace, BusinessError> {
    let pool = pool.clone();
    let actor = actor.clone();
    let target = target.clone();
    PgUnitOfWork::new(pool)
        .run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
            let actor = actor.clone();
            let target = target.clone();
            Box::pin(async move {
                let mut repository = PgBillingWorkspace::new(connection);
                billing_workspace(&actor, &target, &mut repository, NOW).await
            })
        })
        .await
        .map_err(business)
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
    assert_no_public_grants(pool).await;
}

async fn count(pool: &DatabasePool, sql: &str) -> i64 {
    sqlx::query_scalar::<_, i64>(AssertSqlSafe(sql.to_owned()))
        .fetch_one(pool.raw())
        .await
        .unwrap()
}

async fn assert_no_public_grants(pool: &DatabasePool) {
    assert_eq!(
        count(
            pool,
            "SELECT count(*) FROM pg_tables WHERE schemaname='public' AND \
             tablename IN ('billing_accounts','billing_periods','billing_costs','billing_invoices','billing_receipts','billing_audit','billing_evidence','holding_bindings') AND \
             tableowner='erpx_test_admin'"
        )
        .await,
        8
    );
    assert_eq!(
        count(
            pool,
            "SELECT count(*) FROM information_schema.table_privileges WHERE table_schema='public' AND \
             grantee='PUBLIC' AND \
             table_name IN ('billing_accounts','billing_periods','billing_costs','billing_invoices','billing_receipts','billing_audit','billing_evidence','holding_bindings')"
        )
        .await,
        0
    );
}

async fn assert_no_charge_writes(pool: &DatabasePool) {
    assert_eq!(
        count(
            pool,
            "SELECT count(*) FROM billing_costs WHERE holding_id='h001'"
        )
        .await,
        1
    );
    assert_eq!(
        count(
            pool,
            "SELECT count(*) FROM billing_costs WHERE holding_id='h002'"
        )
        .await,
        1
    );
    assert_eq!(
        count(pool, "SELECT count(*) FROM billing_receipts").await,
        0
    );
    assert_eq!(count(pool, "SELECT count(*) FROM billing_audit").await, 2);
    assert_eq!(
        count(
            pool,
            "SELECT version::bigint FROM billing_accounts WHERE holding_id='h001'"
        )
        .await,
        4
    );
    assert_eq!(
        count(
            pool,
            "SELECT version::bigint FROM billing_accounts WHERE holding_id='h002'"
        )
        .await,
        1
    );
    assert_eq!(
        count(
            pool,
            "SELECT count(*) FROM billing_periods WHERE id='period-10' AND costs_complete=TRUE"
        )
        .await,
        1
    );
}

#[tokio::test]
async fn charged_ai_usage_persists_cost_audit_receipt_and_replays_without_duplicate_writes() {
    fixture::with_database_scoped(2, "ai_charge", |pool| async move {
        setup(&pool).await;
        let command = charge(CHARGE_KEY, 4);
        let receipt = run_cost(&pool, &admin(), &target(), &command)
            .await
            .unwrap();
        assert_eq!(receipt.result_json, "{\"ok\":true}");
        let cost = sqlx::query(
            "SELECT holding_id,period_id,category,amount_satang,service_start,service_end,note,simulated,evidence_id,invoice_id,original_invoice_id,created_at FROM billing_costs WHERE id=$1",
        )
        .bind(CHARGE_COST_ID)
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(cost.get::<String, _>("holding_id"), "h001");
        assert_eq!(cost.get::<String, _>("period_id"), "period-10");
        assert_eq!(cost.get::<String, _>("category"), "provider_ai");
        assert_eq!(cost.get::<i64, _>("amount_satang"), 18_750);
        assert_eq!(cost.get::<i64, _>("service_start"), PERIOD_START);
        assert_eq!(cost.get::<i64, _>("service_end"), PERIOD_END);
        assert_eq!(cost.get::<String, _>("note"), "Verified AI provider charge");
        assert!(!cost.get::<bool, _>("simulated"));
        assert_eq!(cost.get::<Option<String>, _>("evidence_id"), Some("evidence-1".into()));
        assert_eq!(cost.get::<Option<String>, _>("invoice_id"), None);
        assert_eq!(cost.get::<Option<String>, _>("original_invoice_id"), None);
        assert_eq!(cost.get::<i64, _>("created_at"), NOW.get());
        let audit = sqlx::query(
            "SELECT holding_id,actor,action,reason,details_json,created_at FROM billing_audit WHERE id=$1",
        )
        .bind(CHARGE_AUDIT_ID)
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(audit.get::<String, _>("holding_id"), "h001");
        assert_eq!(audit.get::<String, _>("actor"), "admin");
        assert_eq!(audit.get::<String, _>("action"), "cost");
        assert_eq!(audit.get::<String, _>("reason"), "Charge verified AI provider usage");
        assert_eq!(audit.get::<i64, _>("created_at"), NOW.get());
        let details: serde_json::Value =
            serde_json::from_str(&audit.get::<String, _>("details_json")).unwrap();
        assert_eq!(details["version"], 4);
        assert_eq!(details["reason"], "Charge verified AI provider usage");
        assert_eq!(details["periodId"], "period-10");
        assert_eq!(details["costId"], serde_json::Value::Null);
        assert_eq!(details["category"], "provider_ai");
        assert_eq!(details["amountSatang"], 18_750);
        assert_eq!(details["serviceStart"], PERIOD_START);
        assert_eq!(details["serviceEnd"], PERIOD_END);
        assert_eq!(details["note"], "Verified AI provider charge");
        assert_eq!(details["simulated"], false);
        assert_eq!(details["evidenceId"], "evidence-1");
        assert_eq!(details["originalInvoiceId"], serde_json::Value::Null);
        assert_eq!(
            count(&pool, "SELECT count(*) FROM billing_receipts WHERE id='ai-charge-key-0001'").await,
            1
        );
        assert_eq!(
            count(
                &pool,
                "SELECT version::bigint FROM billing_accounts WHERE holding_id='h001'"
            )
            .await,
            5
        );
        assert_eq!(
            count(
                &pool,
                "SELECT count(*) FROM billing_periods WHERE id='period-10' AND costs_complete=FALSE"
            )
            .await,
            1
        );
        assert_eq!(
            count(&pool, "SELECT count(*) FROM billing_costs WHERE holding_id='h001'").await,
            2
        );
        assert_eq!(
            count(
                &pool,
                "SELECT count(*) FROM billing_audit WHERE holding_id='h001' AND action='cost'"
            )
            .await,
            2
        );

        let workspace = read_workspace(&pool, &admin(), &target()).await.unwrap();
        assert_eq!(workspace.costs.len(), 2);
        let charged = workspace
            .costs
            .iter()
            .find(|cost| cost.id == CHARGE_COST_ID)
            .expect("charged AI cost reads back in the workspace");
        assert_eq!(charged.period_id, "period-10");
        assert_eq!(charged.category, "provider_ai");
        assert_eq!(charged.amount_satang, 18_750);
        assert_eq!(charged.service_start, PERIOD_START);
        assert_eq!(charged.service_end, PERIOD_END);
        assert_eq!(charged.note, "Verified AI provider charge");
        assert!(!charged.simulated);
        assert_eq!(charged.evidence_id.as_deref(), Some("evidence-1"));
        assert_eq!(charged.invoice_id, None);
        assert_eq!(charged.original_invoice_id, None);
        let persisted = workspace
            .audit
            .iter()
            .find(|audit| audit.id == CHARGE_AUDIT_ID)
            .expect("charged AI audit reads back in the workspace");
        assert_eq!(persisted.actor, "admin");
        assert_eq!(persisted.action, "cost");
        assert_eq!(persisted.reason, "Charge verified AI provider usage");
        assert_eq!(persisted.created_at, NOW.get());
        assert!(!workspace.costs.iter().any(|cost| cost.id == "cost-foreign"));
        assert!(!workspace.audit.iter().any(|audit| audit.id == "audit-foreign"));
        let period = workspace
            .periods
            .iter()
            .find(|period| period.id == "period-10")
            .expect("charged period reads back in the workspace");
        assert_eq!(period.support_satang, 50_000);
        assert!(!period.costs_complete);
        assert!(!workspace.periods.iter().any(|period| period.id == "period-foreign"));
        let cost_total: i64 = workspace
            .costs
            .iter()
            .filter(|cost| cost.period_id == "period-10")
            .map(|cost| cost.amount_satang)
            .sum();
        assert_eq!(cost_total, 12_500 + 18_750);
        assert_eq!(period.support_satang + cost_total, 81_250);
        assert_eq!(details["amountSatang"].as_i64(), Some(cost_total - 12_500));
        let issued = workspace
            .invoices
            .iter()
            .find(|invoice| invoice.id == "invoice-1")
            .expect("issued invoice reads back in the workspace");
        assert_eq!(issued.total_satang, 62_500);

        let owner_view = read_workspace(&pool, &owner(&target()), &target())
            .await
            .unwrap();
        assert_eq!(owner_view.costs.len(), 2);
        assert!(owner_view.audit.iter().any(|audit| audit.id == CHARGE_AUDIT_ID));

        let replay = run_cost(&pool, &admin(), &target(), &command)
            .await
            .unwrap();
        assert_eq!(replay, receipt);
        assert_eq!(
            count(&pool, "SELECT count(*) FROM billing_costs WHERE holding_id='h001'").await,
            2
        );
        assert_eq!(
            count(&pool, "SELECT count(*) FROM billing_receipts").await,
            1
        );
        assert_eq!(
            count(
                &pool,
                "SELECT count(*) FROM billing_audit WHERE id='billing-audit-ai-charge-key-0001'"
            )
            .await,
            1
        );
        assert_eq!(
            count(
                &pool,
                "SELECT version::bigint FROM billing_accounts WHERE holding_id='h001'"
            )
            .await,
            5
        );

        let mut changed = charge(CHARGE_KEY, 5);
        if let BillingCostCommand::Record(record) = &mut changed {
            record.note = "Changed after the charge".into();
        }
        let error = run_cost(&pool, &admin(), &target(), &changed)
            .await
            .unwrap_err();
        assert_eq!(business(error).code, "KEY_CONFLICT");
        assert_eq!(
            count(&pool, "SELECT count(*) FROM billing_costs WHERE holding_id='h001'").await,
            2
        );
        assert_eq!(
            count(
                &pool,
                "SELECT version::bigint FROM billing_accounts WHERE holding_id='h001'"
            )
            .await,
            5
        );
    })
    .await;
}

#[tokio::test]
async fn rejected_ai_usage_writes_nothing_for_unscoped_or_foreign_requests() {
    fixture::with_database_scoped(2, "ai_reject", |pool| async move {
        setup(&pool).await;
        assert_no_charge_writes(&pool).await;

        let error = run_cost(
            &pool,
            &owner(&target()),
            &target(),
            &charge("ai-rejected-key-0001", 4),
        )
        .await
        .unwrap_err();
        assert_eq!(business(error).code, "FORBIDDEN");

        let error = run_cost(
            &pool,
            &auditor(),
            &target(),
            &charge("ai-rejected-key-0002", 4),
        )
        .await
        .unwrap_err();
        assert_eq!(business(error).code, "FORBIDDEN");

        let error = run_cost(
            &pool,
            &expired(),
            &target(),
            &charge("ai-rejected-key-0003", 4),
        )
        .await
        .unwrap_err();
        assert_eq!(business(error).code, "WORK_CONTEXT_CHANGED");

        let error = run_cost(
            &pool,
            &admin(),
            &HoldingId::new("h003").unwrap(),
            &charge("ai-rejected-key-0004", 4),
        )
        .await
        .unwrap_err();
        assert_eq!(business(error).code, "ERPX_NOT_CUSTOMER");

        let mut foreign_evidence = charge("ai-rejected-key-0005", 4);
        if let BillingCostCommand::Record(record) = &mut foreign_evidence {
            record.evidence_id = Some(RecordId::new("evidence-foreign").unwrap());
        }
        let error = run_cost(&pool, &admin(), &target(), &foreign_evidence)
            .await
            .unwrap_err();
        assert_eq!(business(error).code, "INVALID_EVIDENCE");

        let mut foreign_period = charge("ai-rejected-key-0006", 4);
        if let BillingCostCommand::Record(record) = &mut foreign_period {
            record.period_id = RecordId::new("period-foreign").unwrap();
        }
        let error = run_cost(&pool, &admin(), &target(), &foreign_period)
            .await
            .unwrap_err();
        assert_eq!(business(error).code, "PERIOD_REQUIRED");

        let error = run_cost(
            &pool,
            &admin(),
            &target(),
            &charge("ai-rejected-key-0007", 3),
        )
        .await
        .unwrap_err();
        assert_eq!(business(error).code, "VERSION_CONFLICT");

        let mut missing_evidence = charge("ai-rejected-key-0008", 4);
        if let BillingCostCommand::Record(record) = &mut missing_evidence {
            record.evidence_id = None;
        }
        let error = run_cost(&pool, &admin(), &target(), &missing_evidence)
            .await
            .unwrap_err();
        assert_eq!(business(error).code, "EVIDENCE_REQUIRED");

        let mut negative = charge("ai-rejected-key-0009", 4);
        if let BillingCostCommand::Record(record) = &mut negative {
            record.amount_satang = -100;
        }
        let error = run_cost(&pool, &admin(), &target(), &negative)
            .await
            .unwrap_err();
        assert_eq!(business(error).code, "INVALID_COST");

        assert_no_charge_writes(&pool).await;
        assert_eq!(
            count(
                &pool,
                "SELECT count(*) FROM billing_receipts WHERE id LIKE 'ai-rejected-key-%'"
            )
            .await,
            0
        );
        assert_eq!(
            count(
                &pool,
                "SELECT count(*) FROM billing_audit WHERE id LIKE 'billing-audit-ai-rejected-key-%'"
            )
            .await,
            0
        );

        let workspace = read_workspace(&pool, &auditor(), &target()).await.unwrap();
        assert_eq!(workspace.costs.len(), 1);
        assert_eq!(workspace.costs[0].id, "cost-1");
        assert!(
            !workspace
                .audit
                .iter()
                .any(|audit| audit.id == "audit-foreign")
        );

        let error = read_workspace(&pool, &owner(&foreign()), &target())
            .await
            .unwrap_err();
        assert_eq!(error.code, "FORBIDDEN");
        let error = read_workspace(&pool, &expired(), &target())
            .await
            .unwrap_err();
        assert_eq!(error.code, "WORK_CONTEXT_CHANGED");
    })
    .await;
}

#[tokio::test]
async fn charged_ai_usage_rolls_back_when_audit_persistence_fails() {
    fixture::with_database_scoped(2, "ai_audit", |pool| async move {
        setup(&pool).await;
        sqlx::query(
            "INSERT INTO billing_audit(id,holding_id,actor,action,reason,details_json,created_at) \
             VALUES($1,'h001','admin','cost','Preexisting collision','{}',700)",
        )
        .bind("billing-audit-ai-charge-key-0002")
        .execute(pool.raw())
        .await
        .unwrap();
        let error = run_cost(&pool, &admin(), &target(), &charge("ai-charge-key-0002", 4))
            .await
            .unwrap_err();
        assert!(matches!(error, PgTransactionError::Persistence(_)));
        assert_eq!(
            count(
                &pool,
                "SELECT count(*) FROM billing_costs WHERE id='billing-cost-ai-charge-key-0002'"
            )
            .await,
            0
        );
        assert_eq!(
            count(
                &pool,
                "SELECT count(*) FROM billing_costs WHERE holding_id='h001'"
            )
            .await,
            1
        );
        assert_eq!(
            count(
                &pool,
                "SELECT count(*) FROM billing_receipts WHERE id='ai-charge-key-0002'"
            )
            .await,
            0
        );
        assert_eq!(
            count(
                &pool,
                "SELECT count(*) FROM billing_audit WHERE id='billing-audit-ai-charge-key-0002'"
            )
            .await,
            1
        );
        assert_eq!(
            count(
                &pool,
                "SELECT version::bigint FROM billing_accounts WHERE holding_id='h001'"
            )
            .await,
            4
        );
        assert_eq!(
            count(
                &pool,
                "SELECT count(*) FROM billing_periods WHERE id='period-10' AND costs_complete=TRUE"
            )
            .await,
            1
        );
        assert_eq!(
            sqlx::query_scalar::<_, String>(
                "SELECT reason FROM billing_audit WHERE id='billing-audit-ai-charge-key-0002'",
            )
            .fetch_one(pool.raw())
            .await
            .unwrap(),
            "Preexisting collision"
        );
        let workspace = read_workspace(&pool, &admin(), &target()).await.unwrap();
        assert_eq!(workspace.costs.len(), 1);
        assert_eq!(workspace.costs[0].id, "cost-1");
        let collision = workspace
            .audit
            .iter()
            .find(|audit| audit.id == "billing-audit-ai-charge-key-0002")
            .expect("preexisting audit reads back unchanged");
        assert_eq!(collision.reason, "Preexisting collision");
        sqlx::query("DELETE FROM billing_audit WHERE id=$1")
            .bind("billing-audit-ai-charge-key-0002")
            .execute(pool.raw())
            .await
            .unwrap();
        let receipt = run_cost(&pool, &admin(), &target(), &charge("ai-charge-key-0002", 4))
            .await
            .unwrap();
        assert_eq!(receipt.result_json, "{\"ok\":true}");
        assert_eq!(
            count(
                &pool,
                "SELECT count(*) FROM billing_costs WHERE id='billing-cost-ai-charge-key-0002'"
            )
            .await,
            1
        );
        assert_eq!(
            count(
                &pool,
                "SELECT count(*) FROM billing_receipts WHERE id='ai-charge-key-0002'"
            )
            .await,
            1
        );
        assert_eq!(
            sqlx::query_scalar::<_, String>(
                "SELECT reason FROM billing_audit WHERE id='billing-audit-ai-charge-key-0002'",
            )
            .fetch_one(pool.raw())
            .await
            .unwrap(),
            "Charge verified AI provider usage"
        );
        assert_eq!(
            count(
                &pool,
                "SELECT version::bigint FROM billing_accounts WHERE holding_id='h001'"
            )
            .await,
            5
        );
        assert_eq!(
            count(
                &pool,
                "SELECT count(*) FROM billing_periods WHERE id='period-10' AND costs_complete=FALSE"
            )
            .await,
            1
        );
    })
    .await;
}

#[tokio::test]
async fn duplicate_receipt_with_altered_tenant_or_cost_fails_closed() {
    fixture::with_database_scoped(2, "ai_dup", |pool| async move {
        setup(&pool).await;
        let command = charge(CHARGE_KEY, 4);
        let receipt = run_cost(&pool, &admin(), &target(), &command)
            .await
            .unwrap();
        assert_eq!(receipt.result_json, "{\"ok\":true}");

        let mut altered_cost = charge(CHARGE_KEY, 5);
        if let BillingCostCommand::Record(record) = &mut altered_cost {
            record.amount_satang = 9_999;
        }
        let error = run_cost(&pool, &admin(), &target(), &altered_cost)
            .await
            .unwrap_err();
        assert_eq!(business(error).code, "KEY_CONFLICT");

        let error = run_cost(&pool, &admin(), &foreign(), &command)
            .await
            .unwrap_err();
        assert_eq!(business(error).code, "KEY_CONFLICT");

        let mut foreign_altered = charge(CHARGE_KEY, 1);
        if let BillingCostCommand::Record(record) = &mut foreign_altered {
            record.amount_satang = 9_999;
        }
        let error = run_cost(&pool, &admin(), &foreign(), &foreign_altered)
            .await
            .unwrap_err();
        assert_eq!(business(error).code, "KEY_CONFLICT");

        assert_eq!(
            sqlx::query_scalar::<_, i64>(
                "SELECT amount_satang FROM billing_costs WHERE id=$1",
            )
            .bind(CHARGE_COST_ID)
            .fetch_one(pool.raw())
            .await
            .unwrap(),
            18_750
        );
        assert_eq!(
            count(
                &pool,
                "SELECT count(*) FROM billing_costs WHERE amount_satang=9999"
            )
            .await,
            0
        );
        assert_eq!(
            count(
                &pool,
                "SELECT count(*) FROM billing_costs WHERE holding_id='h001'"
            )
            .await,
            2
        );
        assert_eq!(
            count(
                &pool,
                "SELECT count(*) FROM billing_costs WHERE holding_id='h002'"
            )
            .await,
            1
        );
        assert_eq!(count(&pool, "SELECT count(*) FROM billing_receipts").await, 1);
        assert_eq!(
            count(
                &pool,
                "SELECT count(*) FROM billing_audit WHERE id='billing-audit-ai-charge-key-0001'"
            )
            .await,
            1
        );
        assert_eq!(
            count(
                &pool,
                "SELECT count(*) FROM billing_audit WHERE holding_id='h002'"
            )
            .await,
            1
        );
        assert_eq!(
            count(
                &pool,
                "SELECT version::bigint FROM billing_accounts WHERE holding_id='h001'"
            )
            .await,
            5
        );
        assert_eq!(
            count(
                &pool,
                "SELECT version::bigint FROM billing_accounts WHERE holding_id='h002'"
            )
            .await,
            1
        );
        assert_eq!(
            count(
                &pool,
                "SELECT count(*) FROM billing_periods WHERE id='period-10' AND costs_complete=FALSE"
            )
            .await,
            1
        );

        let replay = run_cost(&pool, &admin(), &target(), &command)
            .await
            .unwrap();
        assert_eq!(replay, receipt);
        assert_eq!(count(&pool, "SELECT count(*) FROM billing_receipts").await, 1);
        assert_eq!(
            count(
                &pool,
                "SELECT count(*) FROM billing_costs WHERE holding_id='h001'"
            )
            .await,
            2
        );
    })
    .await;
}
