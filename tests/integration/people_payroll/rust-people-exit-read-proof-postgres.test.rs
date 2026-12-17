use erpx_people_payroll_server::public::native_people_list::{
    ListPeopleQuery, PgPeopleListRead, list_people,
};
use erpx_people_payroll_server::public::payroll_run::{
    PayrollCommandActor, payroll_run_detail_on,
};
use erpx_people_payroll_server::public::payroll_summary::{
    PayrollReadActor, PayrollRunRow, PayrollSummaryRow, PgPayrollRead, payroll_runs,
    payroll_summary,
};
use erpx_platform_runtime_server::public::postgres::{
    DatabaseConfig, DatabasePool, MigrationTrack, PgTransactionError, PgUnitOfWork, PoolLimits,
    TransactionOptions, connect_pool, load_migrations, migrate_database,
};
use erpx_platform_shared_server::public::{
    BusinessError, CompanyId, FailureKind, HoldingId, RecordId, TimestampMillis,
};
use serde_json::Value;
use sqlx::{AssertSqlSafe, Connection, PgConnection, Row, postgres::PgConnectOptions};
use std::{
    str::FromStr,
    sync::atomic::{AtomicU64, Ordering},
    time::Duration,
};

const NOW: TimestampMillis = TimestampMillis::new(1_800_000_000_000);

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

fn denied_business<T: std::fmt::Debug>(result: Result<T, BusinessError>, kind: FailureKind, code: &str) {
    let error = result.unwrap_err();
    assert_eq!(error.kind, kind);
    assert_eq!(error.code, code);
}

fn read_actor(company: &str, permissions: &[&str]) -> PayrollReadActor {
    PayrollReadActor {
        company_id: CompanyId::new(company).unwrap(),
        branch_id: None,
        department_id: None,
        permissions: permissions
            .iter()
            .map(|value| (*value).to_owned())
            .collect(),
        expires_at: NOW.get() + 100_000,
    }
}

fn command_actor(company: &str, permissions: &[&str]) -> PayrollCommandActor {
    PayrollCommandActor {
        user_id: "owner".into(),
        holding_id: HoldingId::new("holding").unwrap(),
        company_id: CompanyId::new(company).unwrap(),
        branch_id: None,
        department_id: None,
        assignment_id: "assignment".into(),
        role: "payroll".into(),
        permissions: permissions
            .iter()
            .map(|value| (*value).to_owned())
            .collect(),
        work_context: "a".repeat(64),
        expires_at: NOW.get() + 100_000,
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
         ('foreign','company','foreign','Foreign',NULL,'foreign',NULL,'active',1),\
         ('branch','branch','branch','Bangkok branch',NULL,'company',NULL,'active',1),\
         ('other-branch','branch','other-branch','Other branch',NULL,'company',NULL,'active',1),\
         ('foreign-branch','branch','foreign-branch','Foreign branch',NULL,'foreign',NULL,'active',1);\
         INSERT INTO hr_people(id,user_id,company_id,legal_name,preferred_name,email,country_code,status,version,created_by,created_at,updated_at,merged_into_id) VALUES \
         ('person-owner','owner','company','Fixture person','Fixture','owner@example.test','TH','active',1,'user',0,0,NULL),\
         ('person-two',NULL,'company','Fixture person two','Fixture two',NULL,'TH','active',1,'user',0,0,NULL),\
         ('foreign-person',NULL,'foreign','Foreign person','Foreign',NULL,'US','active',1,'user',0,0,NULL);\
         INSERT INTO hr_pay_groups(id,company_id,name,country_code,currency,frequency,timezone,created_by,created_at,updated_at) VALUES \
         ('group','company','Monthly','TH','THB','monthly','Asia/Bangkok','user',0,0),\
         ('foreign-group','foreign','Foreign monthly','US','USD','monthly','UTC','user',0,0);\
         INSERT INTO hr_engagements(id,person_id,company_id,branch_id,worker_type,employment_type,status,start_date,job_title,currency,pay_group_id,created_by,created_at,updated_at) VALUES \
         ('engagement-owner','person-owner','company','branch','employee','salaried','active','2026-01-01','Engineer','THB','group','user',0,0),\
         ('engagement-two','person-two','company','other-branch','employee','salaried','active','2026-01-01','Fixture two','THB','group','user',0,0),\
         ('foreign-engagement','foreign-person','foreign','foreign-branch','employee','salaried','active','2026-01-01','Foreign','USD','foreign-group','user',0,0);\
         INSERT INTO hr_payroll_runs(id,company_id,pay_group_id,period_start,period_end,pay_date,currency,mode,status,revision,totals_json,version,created_by,created_at,updated_at) VALUES \
         ('run-oct-thb','company','group','2026-10-01','2026-10-31','2026-10-31','THB','production','posted',1,'{\"net\":1350000,\"gross\":1500000}',1,'user',1,1),\
         ('run-oct-usd','company','group','2026-10-01','2026-10-31','2026-10-31','USD','production','posted',2,'{\"net\":9000}',1,'user',2,2),\
         ('run-nov-thb','company','group','2026-11-01','2026-11-30','2026-11-30','THB','preview','preview',1,'{}',1,'user',3,3),\
         ('run-foreign','foreign','foreign-group','2026-10-01','2026-10-31','2026-10-31','USD','production','posted',1,'{\"net\":700}',1,'user',4,4);\
         INSERT INTO hr_payroll_items(id,run_id,engagement_id,worker_type,input_snapshot_json,result_json,gross_minor,deductions_minor,employer_cost_minor,net_minor,currency,status,created_at) VALUES \
         ('item-1','run-oct-thb','engagement-owner','employee','{}','{}',1000000,100000,50000,900000,'THB','posted',1),\
         ('item-2','run-oct-thb','engagement-two','employee','{}','{}',500000,50000,25000,450000,'THB','posted',2),\
         ('item-3','run-oct-usd','engagement-owner','employee','{}','{}',10000,1000,500,9000,'USD','posted',3),\
         ('item-4','run-nov-thb','engagement-owner','employee','{}','{}',999,99,49,899,'THB','calculated',4),\
         ('item-5','run-foreign','foreign-engagement','employee','{}','{}',777,77,7,700,'USD','posted',5);\
         INSERT INTO hr_payment_batches(id,company_id,source_type,source_id,currency,status,format_code,total_minor,version,created_by,created_at,updated_at) VALUES \
         ('batch','company','payroll','run-oct-thb','THB','settled','generic-csv',1350000,1,'user',5,5),\
         ('batch-cancelled','company','payroll','run-oct-thb','THB','cancelled','generic-csv',1,1,'user',6,6);",
    )
    .execute(pool.raw())
    .await
    .unwrap();
}

async fn summary_rows(
    pool: &DatabasePool,
    actor: PayrollReadActor,
    month: Option<&str>,
) -> Result<Vec<PayrollSummaryRow>, PgTransactionError<BusinessError>> {
    let month = month.map(str::to_owned);
    PgUnitOfWork::new(pool.clone())
        .run::<Vec<PayrollSummaryRow>, BusinessError, _>(
            TransactionOptions::default(),
            move |connection| {
                let current = actor.clone();
                let month = month.clone();
                Box::pin(async move {
                    let mut reader = PgPayrollRead::new(connection);
                    payroll_summary(&current, &mut reader, month.as_deref(), NOW).await
                })
            },
        )
        .await
}

async fn run_rows(
    pool: &DatabasePool,
    actor: PayrollReadActor,
) -> Result<Vec<PayrollRunRow>, PgTransactionError<BusinessError>> {
    PgUnitOfWork::new(pool.clone())
        .run::<Vec<PayrollRunRow>, BusinessError, _>(
            TransactionOptions::default(),
            move |connection| {
                let current = actor.clone();
                Box::pin(async move {
                    let mut reader = PgPayrollRead::new(connection);
                    payroll_runs(&current, &mut reader, NOW).await
                })
            },
        )
        .await
}

async fn detail_value(
    pool: &DatabasePool,
    actor: PayrollCommandActor,
    run_id: &str,
) -> Result<Value, BusinessError> {
    let run_id = run_id.to_owned();
    let result = PgUnitOfWork::new(pool.clone())
        .run::<Value, BusinessError, _>(TransactionOptions::default(), move |connection| {
            let current = actor.clone();
            let run_id = run_id.clone();
            Box::pin(async move {
                payroll_run_detail_on(&mut *connection, &current, &run_id, NOW)
                    .await
                    .map_err(PgTransactionError::Business)
            })
        })
        .await;
    match result {
        Ok(value) => Ok(value),
        Err(PgTransactionError::Business(error)) => Err(error),
        Err(other) => panic!("expected an owner business failure, got {other:?}"),
    }
}

async fn people_rows(
    pool: &DatabasePool,
    query: ListPeopleQuery,
) -> Result<Vec<erpx_people_payroll_server::public::native_people_list::PersonListRow>, BusinessError>
{
    let reader = PgPeopleListRead::new(pool.clone());
    list_people(&reader, &query).await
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
        let name = format!("erpx_dev_rust_peopleexit_{token}");
        let lease = format!("erpx-rust-people-exit-test:{token}");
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
fn summary_read_allowed_denied_missing_and_reread() {
    with_database(|pool| {
        Box::pin(async move {
            setup(&pool).await;
            let granted = read_actor("company", &["payroll.read"]);
            let rows = summary_rows(&pool, granted.clone(), None).await.unwrap();
            assert_eq!(rows.len(), 2);
            assert_eq!(rows[0].pay_month, "2026-10");
            assert_eq!(rows[0].currency, "THB");
            assert_eq!(rows[0].run_count, 1);
            assert_eq!(rows[0].headcount, 2);
            assert_eq!(rows[0].gross_minor, 1_500_000);
            assert_eq!(rows[0].deductions_minor, 150_000);
            assert_eq!(rows[0].employer_cost_minor, 75_000);
            assert_eq!(rows[0].net_minor, 1_350_000);
            assert_eq!(rows[1].currency, "USD");
            assert_eq!(rows[1].net_minor, 9_000);
            let october = summary_rows(&pool, granted.clone(), Some("2026-10"))
                .await
                .unwrap();
            assert_eq!(october, rows);
            let november = summary_rows(&pool, granted.clone(), Some("2026-11"))
                .await
                .unwrap();
            assert!(november.is_empty());
            let reread = summary_rows(&pool, granted.clone(), None).await.unwrap();
            assert_eq!(reread, rows);
            let foreign = read_actor("foreign", &["payroll.read"]);
            let foreign_rows = summary_rows(&pool, foreign, None).await.unwrap();
            assert_eq!(foreign_rows.len(), 1);
            assert_eq!(foreign_rows[0].company_id, "foreign");
            assert_eq!(foreign_rows[0].net_minor, 700);
            let ghost = read_actor("ghost", &["payroll.read"]);
            assert!(summary_rows(&pool, ghost, None).await.unwrap().is_empty());
            denied(
                summary_rows(&pool, read_actor("company", &[]), None).await,
                FailureKind::Forbidden,
                "PERMISSION_REQUIRED",
            );
            denied(
                summary_rows(
                    &pool,
                    read_actor("company", &["payroll.payment.read"]),
                    None,
                )
                .await,
                FailureKind::Forbidden,
                "PERMISSION_REQUIRED",
            );
            let mut branch = granted.clone();
            branch.branch_id = Some(RecordId::new("branch").unwrap());
            denied(
                summary_rows(&pool, branch, None).await,
                FailureKind::Forbidden,
                "COMPANY_PAYROLL_SCOPE_REQUIRED",
            );
            let mut expired = granted.clone();
            expired.expires_at = NOW.get();
            denied(
                summary_rows(&pool, expired, None).await,
                FailureKind::Conflict,
                "WORK_CONTEXT_CHANGED",
            );
            denied(
                summary_rows(&pool, granted.clone(), Some("2026-13")).await,
                FailureKind::InvalidInput,
                "INVALID_PAY_MONTH",
            );
            let immutable = sqlx::query("UPDATE hr_payroll_items SET net_minor=950000 WHERE id='item-1'")
                .execute(pool.raw())
                .await
                .unwrap_err();
            assert_eq!(
                immutable.as_database_error().and_then(|e| e.code()).as_deref(),
                Some("23514")
            );
            sqlx::raw_sql(
                "UPDATE hr_payroll_items SET status='posted' WHERE id='item-4';\
                 UPDATE hr_payroll_runs SET status='posted' WHERE id='run-nov-thb';",
            )
            .execute(pool.raw())
            .await
            .unwrap();
            let promoted = summary_rows(&pool, granted, None).await.unwrap();
            assert_eq!(promoted.len(), 3);
            assert_eq!(promoted[0].pay_month, "2026-11");
            assert_eq!(promoted[0].net_minor, 899);
            assert_eq!(promoted[1], rows[0]);
            assert_eq!(promoted[2], rows[1]);
        })
    });
}

#[test]
fn runs_read_allowed_denied_missing_and_reread() {
    with_database(|pool| {
        Box::pin(async move {
            setup(&pool).await;
            let granted = read_actor("company", &["payroll.read"]);
            let full = run_rows(&pool, granted.clone()).await.unwrap();
            assert_eq!(
                full.iter().map(|row| row.id.as_str()).collect::<Vec<_>>(),
                vec!["run-nov-thb", "run-oct-usd", "run-oct-thb"]
            );
            assert!(full.iter().all(|row| row.pay_group_id.as_deref() == Some("group")));
            assert!(full.iter().all(|row| row.totals_json.is_some()));
            assert!(full.iter().all(|row| row.net_payable_minor.is_none()));
            assert_eq!(
                full[2].totals_json.as_deref(),
                Some("{\"net\":1350000,\"gross\":1500000}")
            );
            let reread = run_rows(&pool, granted.clone()).await.unwrap();
            assert_eq!(reread, full);
            let payment_only = run_rows(
                &pool,
                read_actor("company", &["payroll.payment.read"]),
            )
            .await
            .unwrap();
            assert_eq!(
                payment_only
                    .iter()
                    .map(|row| row.id.as_str())
                    .collect::<Vec<_>>(),
                vec!["run-oct-usd", "run-oct-thb"]
            );
            assert!(payment_only.iter().all(|row| row.pay_group_id.is_none()));
            assert!(payment_only.iter().all(|row| row.totals_json.is_none()));
            let thb = payment_only
                .iter()
                .find(|row| row.id == "run-oct-thb")
                .unwrap();
            assert_eq!(thb.payment_batch_id.as_deref(), Some("batch"));
            assert_eq!(thb.payment_status.as_deref(), Some("settled"));
            assert_eq!(thb.net_payable_minor, Some(1_350_000));
            let usd = payment_only
                .iter()
                .find(|row| row.id == "run-oct-usd")
                .unwrap();
            assert_eq!(usd.payment_batch_id, None);
            assert_eq!(usd.payment_status, None);
            assert_eq!(usd.net_payable_minor, None);
            let foreign = run_rows(&pool, read_actor("foreign", &["payroll.read"]))
                .await
                .unwrap();
            assert_eq!(
                foreign.iter().map(|row| row.id.as_str()).collect::<Vec<_>>(),
                vec!["run-foreign"]
            );
            assert!(run_rows(&pool, read_actor("ghost", &["payroll.read"]))
                .await
                .unwrap()
                .is_empty());
            denied(
                run_rows(&pool, read_actor("company", &[])).await,
                FailureKind::Forbidden,
                "PERMISSION_REQUIRED",
            );
            let mut branch = granted.clone();
            branch.branch_id = Some(RecordId::new("branch").unwrap());
            denied(
                run_rows(&pool, branch).await,
                FailureKind::Forbidden,
                "COMPANY_PAYROLL_SCOPE_REQUIRED",
            );
            let mut expired = granted;
            expired.expires_at = NOW.get();
            denied(
                run_rows(&pool, expired).await,
                FailureKind::Conflict,
                "WORK_CONTEXT_CHANGED",
            );
            sqlx::query("UPDATE hr_payment_batches SET total_minor=1400000 WHERE id='batch'")
                .execute(pool.raw())
                .await
                .unwrap();
            let after = run_rows(
                &pool,
                read_actor("company", &["payroll.payment.read"]),
            )
            .await
            .unwrap();
            let thb_after = after
                .iter()
                .find(|row| row.id == "run-oct-thb")
                .unwrap();
            assert_eq!(thb_after.net_payable_minor, Some(1_400_000));
            let usd_after = after
                .iter()
                .find(|row| row.id == "run-oct-usd")
                .unwrap();
            assert_eq!(usd_after.net_payable_minor, None);
        })
    });
}

#[test]
fn run_detail_read_allowed_denied_missing_and_reread() {
    with_database(|pool| {
        Box::pin(async move {
            setup(&pool).await;
            let granted = command_actor("company", &["payroll.read"]);
            let detail = detail_value(&pool, granted.clone(), "run-oct-thb")
                .await
                .unwrap();
            assert_eq!(detail["run"]["id"], "run-oct-thb");
            assert_eq!(detail["run"]["status"], "posted");
            assert_eq!(
                detail["run"]["totals_json"],
                "{\"net\":1350000,\"gross\":1500000}"
            );
            let items = detail["items"].as_array().unwrap();
            assert_eq!(items.len(), 2);
            assert_eq!(items[0]["legal_name"], "Fixture person");
            assert_eq!(items[0]["net_minor"], 900_000);
            assert_eq!(items[1]["net_minor"], 450_000);
            assert_eq!(detail["paymentBatch"]["id"], "batch");
            assert_eq!(detail["paymentBatch"]["total_minor"], 1_350_000);
            assert!(detail["paymentItems"].as_array().unwrap().is_empty());
            assert!(detail["corrections"].as_array().unwrap().is_empty());
            let reread = detail_value(&pool, granted.clone(), "run-oct-thb")
                .await
                .unwrap();
            assert_eq!(reread, detail);
            let payment_only = detail_value(
                &pool,
                command_actor("company", &["payroll.payment.read"]),
                "run-oct-thb",
            )
            .await
            .unwrap();
            assert_eq!(payment_only["run"]["totals_json"], "{}");
            assert_eq!(payment_only["run"]["input_digest"], Value::Null);
            assert_eq!(payment_only["run"]["error_message"], Value::Null);
            assert!(payment_only["items"].as_array().unwrap().is_empty());
            assert_eq!(payment_only["paymentBatch"]["id"], "batch");
            assert_eq!(payment_only["paymentBatch"]["total_minor"], 1_350_000);
            let no_batch = detail_value(&pool, granted.clone(), "run-oct-usd")
                .await
                .unwrap();
            assert_eq!(no_batch["run"]["id"], "run-oct-usd");
            assert_eq!(no_batch["paymentBatch"], Value::Null);
            assert!(no_batch["paymentItems"].as_array().unwrap().is_empty());
            let foreign_detail = detail_value(
                &pool,
                command_actor("foreign", &["payroll.read"]),
                "run-foreign",
            )
            .await
            .unwrap();
            assert_eq!(foreign_detail["run"]["id"], "run-foreign");
            assert_eq!(foreign_detail["paymentBatch"], Value::Null);
            denied_business(
                detail_value(&pool, granted.clone(), "run-missing").await,
                FailureKind::NotFound,
                "PAYROLL_RUN_NOT_FOUND",
            );
            denied_business(
                detail_value(
                    &pool,
                    command_actor("foreign", &["payroll.read"]),
                    "run-oct-thb",
                )
                .await,
                FailureKind::NotFound,
                "PAYROLL_RUN_NOT_FOUND",
            );
            denied_business(
                detail_value(&pool, granted.clone(), "run-foreign").await,
                FailureKind::NotFound,
                "PAYROLL_RUN_NOT_FOUND",
            );
            denied_business(
                detail_value(&pool, command_actor("company", &[]), "run-oct-thb").await,
                FailureKind::Forbidden,
                "PERMISSION_REQUIRED",
            );
            let mut branch = granted.clone();
            branch.branch_id = Some(RecordId::new("branch").unwrap());
            denied_business(
                detail_value(&pool, branch, "run-oct-thb").await,
                FailureKind::Forbidden,
                "COMPANY_PAYROLL_SCOPE_REQUIRED",
            );
            let mut expired = granted.clone();
            expired.expires_at = NOW.get();
            denied_business(
                detail_value(&pool, expired, "run-oct-thb").await,
                FailureKind::Conflict,
                "WORK_CONTEXT_CHANGED",
            );
            let immutable = sqlx::query(
                "UPDATE hr_payroll_runs SET totals_json=$1 WHERE id='run-oct-thb'",
            )
            .bind("{\"net\":1400000}")
            .execute(pool.raw())
            .await
            .unwrap_err();
            assert_eq!(
                immutable.as_database_error().and_then(|e| e.code()).as_deref(),
                Some("23514")
            );
            let preview = detail_value(&pool, granted.clone(), "run-nov-thb")
                .await
                .unwrap();
            assert_eq!(preview["run"]["totals_json"], "{}");
            assert_eq!(preview["paymentBatch"], Value::Null);
            sqlx::query(
                "UPDATE hr_payroll_runs SET totals_json=$1 WHERE id='run-nov-thb'",
            )
            .bind("{\"net\":899}")
            .execute(pool.raw())
            .await
            .unwrap();
            let after = detail_value(&pool, granted, "run-nov-thb").await.unwrap();
            assert_eq!(after["run"]["totals_json"], "{\"net\":899}");
            assert_eq!(after["items"].as_array().unwrap().len(), 1);
            assert_eq!(after["paymentBatch"], Value::Null);
        })
    });
}

#[test]
fn people_list_read_allowed_denied_missing_and_reread() {
    with_database(|pool| {
        Box::pin(async move {
            setup(&pool).await;
            let all = people_rows(
                &pool,
                ListPeopleQuery::new("company", None, None, None, None),
            )
            .await
            .unwrap();
            assert_eq!(
                all.iter().map(|row| row.id.as_deref()).collect::<Vec<_>>(),
                vec![Some("person-owner"), Some("person-two")]
            );
            assert_eq!(all[0].legal_name.as_deref(), Some("Fixture person"));
            assert_eq!(all[0].branch_name.as_deref(), Some("Bangkok branch"));
            assert_eq!(all[0].job_title.as_deref(), Some("Engineer"));
            assert_eq!(all[0].engagement_id.as_deref(), Some("engagement-owner"));
            assert_eq!(all[1].branch_name.as_deref(), Some("Other branch"));
            let reread = people_rows(
                &pool,
                ListPeopleQuery::new("company", None, None, None, None),
            )
            .await
            .unwrap();
            assert_eq!(reread, all);
            let branch = people_rows(
                &pool,
                ListPeopleQuery::new("company", Some("branch"), None, None, None),
            )
            .await
            .unwrap();
            assert_eq!(
                branch.iter().map(|row| row.id.as_deref()).collect::<Vec<_>>(),
                vec![Some("person-owner")]
            );
            let no_department = people_rows(
                &pool,
                ListPeopleQuery::new("company", None, Some("dept-1"), None, None),
            )
            .await
            .unwrap();
            assert!(no_department.is_empty());
            sqlx::raw_sql(
                "INSERT INTO organization_nodes(id,kind,slug,display_name,parent_id,company_id,branch_id,status,hierarchy_revision) VALUES \
                 ('node-x','branch','bangkok-branch','Bangkok X branch',NULL,'company',NULL,'active',1),\
                 ('dept-node','department','engineering','Engineering',NULL,'company','node-x','active',1);\
                 INSERT INTO hr_people(id,user_id,company_id,legal_name,preferred_name,email,country_code,status,version,created_by,created_at,updated_at,merged_into_id) VALUES \
                 ('person-three',NULL,'company','Fixture person three','Fixture three',NULL,'TH','active',1,'user',0,0,NULL);\
                 INSERT INTO hr_engagements(id,person_id,company_id,branch_id,department_id,worker_type,employment_type,status,start_date,job_title,currency,pay_group_id,created_by,created_at,updated_at) VALUES \
                 ('engagement-three','person-three','company','node-x','dept-node','employee','salaried','active','2026-01-01','Fixture three','THB','group','user',0,0);",
            )
            .execute(pool.raw())
            .await
            .unwrap();
            let by_branch_slug = people_rows(
                &pool,
                ListPeopleQuery::new("company", Some("bangkok-branch"), None, None, None),
            )
            .await
            .unwrap();
            assert_eq!(
                by_branch_slug.iter().map(|row| row.id.as_deref()).collect::<Vec<_>>(),
                vec![Some("person-three")]
            );
            assert_eq!(by_branch_slug[0].branch_name.as_deref(), Some("Bangkok X branch"));
            assert!(people_rows(
                &pool,
                ListPeopleQuery::new("company", Some("node-x"), None, None, None),
            )
            .await
            .unwrap()
            .is_empty());
            assert!(people_rows(
                &pool,
                ListPeopleQuery::new("company", Some("no-such-branch"), None, None, None),
            )
            .await
            .unwrap()
            .is_empty());
            assert!(people_rows(
                &pool,
                ListPeopleQuery::new("foreign", Some("bangkok-branch"), None, None, None),
            )
            .await
            .unwrap()
            .is_empty());
            let other_branch = people_rows(
                &pool,
                ListPeopleQuery::new("company", Some("other-branch"), None, None, None),
            )
            .await
            .unwrap();
            assert_eq!(
                other_branch.iter().map(|row| row.id.as_deref()).collect::<Vec<_>>(),
                vec![Some("person-two")]
            );
            let by_department_slug = people_rows(
                &pool,
                ListPeopleQuery::new("company", None, Some("engineering"), None, None),
            )
            .await
            .unwrap();
            assert_eq!(
                by_department_slug.iter().map(|row| row.id.as_deref()).collect::<Vec<_>>(),
                vec![Some("person-three")]
            );
            let by_filter_department = people_rows(
                &pool,
                ListPeopleQuery::new("company", None, None, None, Some("dept-node")),
            )
            .await
            .unwrap();
            assert_eq!(
                by_filter_department.iter().map(|row| row.id.as_deref()).collect::<Vec<_>>(),
                vec![Some("person-three")]
            );
            let foreign = people_rows(
                &pool,
                ListPeopleQuery::new("foreign", None, None, None, None),
            )
            .await
            .unwrap();
            assert_eq!(
                foreign.iter().map(|row| row.id.as_deref()).collect::<Vec<_>>(),
                vec![Some("foreign-person")]
            );
            assert_eq!(foreign[0].branch_name.as_deref(), Some("Foreign branch"));
            assert!(people_rows(
                &pool,
                ListPeopleQuery::new("ghost", None, None, None, None),
            )
            .await
            .unwrap()
            .is_empty());
            denied_business(
                people_rows(
                    &pool,
                    ListPeopleQuery::new("bad company", None, None, None, None),
                )
                .await,
                FailureKind::InvalidInput,
                "PEOPLE_PAYROLL_PEOPLE_LIST_REQUEST_INVALID",
            );
            denied_business(
                people_rows(
                    &pool,
                    ListPeopleQuery::new("", None, None, None, None),
                )
                .await,
                FailureKind::InvalidInput,
                "PEOPLE_PAYROLL_PEOPLE_LIST_REQUEST_INVALID",
            );
            denied_business(
                people_rows(
                    &pool,
                    ListPeopleQuery::new("company", Some("bad branch"), None, None, None),
                )
                .await,
                FailureKind::InvalidInput,
                "PEOPLE_PAYROLL_PEOPLE_LIST_REQUEST_INVALID",
            );
            sqlx::query("UPDATE hr_people SET legal_name='Zebra person' WHERE id='person-owner'")
                .execute(pool.raw())
                .await
                .unwrap();
            let after = people_rows(
                &pool,
                ListPeopleQuery::new("company", None, None, None, None),
            )
            .await
            .unwrap();
            assert_eq!(
                after.iter().map(|row| row.id.as_deref()).collect::<Vec<_>>(),
                vec![Some("person-three"), Some("person-two"), Some("person-owner")]
            );
            assert_eq!(after[2].legal_name.as_deref(), Some("Zebra person"));
            assert_eq!(after[1], all[1]);
            assert_eq!(after[0], by_branch_slug[0]);
        })
    });
}

