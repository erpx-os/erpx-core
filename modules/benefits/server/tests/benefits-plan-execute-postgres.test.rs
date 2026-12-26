#![allow(dead_code)]
#[path = "../../../../tests/support/rust-postgres.rs"]
mod fixture;

use erpx_benefits_server::public::benefits_plan_execute::{
    PgBenefitsPlanExecutor, execute_plan_statement, transaction_required,
};
use erpx_benefits_server::public::command_http::{
    BenefitsPlanExecutePort, BenefitsPlanExecuteRequest,
};
use erpx_platform_runtime_server::public::http_support::HeaderMap;
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, MigrationTrack, load_migrations, migrate_database,
};
use erpx_platform_shared_server::public::BusinessError;
use serde_json::{Value, json};
use sqlx::Connection;

async fn setup(pool: &DatabasePool) {
    let root =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../migrations/postgres");
    let files = load_migrations(root, MigrationTrack::HoldingWrite)
        .await
        .unwrap();
    migrate_database(pool, MigrationTrack::HoldingWrite, &files)
        .await
        .unwrap();
    sqlx::raw_sql(
        "INSERT INTO hr_people(id,user_id,company_id,legal_name,country_code,status,version,created_by,created_at,updated_at) VALUES \
         ('person-1','owner','company','Owner Worker','TH','active',1,'owner',10,10);\
         INSERT INTO hr_engagements(id,person_id,company_id,branch_id,department_id,worker_type,employment_type,status,start_date,job_title,currency,version,created_by,created_at,updated_at) VALUES \
         ('engagement-1','person-1','company','branch','department','employee','salaried','active','2024-01-01','Engineer','THB',1,'owner',10,10);\
         INSERT INTO benefit_plans(id,company_id,name,provider,coverage_type,currency,employee_deduction_minor,employer_cost_minor,effective_from,effective_to,status,created_by,version,created_at,updated_at) VALUES \
         ('plan-1','company','Health Plus','Synthetic Provider','family','THB',12550,30000,'2026-01-01','2026-12-31','published','owner',1,10,10);\
         INSERT INTO benefit_enrollment_windows(id,company_id,name,opens_on,closes_on,effective_on,status,created_by,version,created_at,updated_at) VALUES \
         ('window-1','company','October enrollment','2026-09-01','2026-10-31','2026-11-01','open','owner',1,10,10);\
         INSERT INTO benefit_dependents(id,company_id,person_id,name,relationship,birth_date,status,created_by,reviewed_by,version,created_at,updated_at) VALUES \
         ('dependent-1','company','person-1','Fixture Child','child','2019-01-01','verified','owner','reviewer',1,10,10);\
         INSERT INTO benefit_elections(id,company_id,person_id,engagement_id,plan_id,plan_version,window_id,window_version,coverage_type,dependent_ids_json,currency,employee_deduction_minor,employer_cost_minor,effective_from,effective_to,status,created_by,version,created_at,updated_at) VALUES \
         ('election-1','company','person-1','engagement-1','plan-1',1,'window-1',1,'family','[]','THB',12550,30000,'2026-01-01',NULL,'elected','owner',1,10,10);\
         INSERT INTO benefit_payroll_inputs(id,election_id,company_id,person_id,engagement_id,currency,employee_deduction_minor,employer_cost_minor,effective_from,effective_to,source_election_version,status,released_by,created_at) VALUES \
         ('input-1','election-1','company','person-1','engagement-1','THB',12550,30000,'2026-01-01',NULL,1,'released','releaser',10);",
    )
    .execute(pool.raw())
    .await
    .unwrap();
}

async fn run(
    executor: &PgBenefitsPlanExecutor,
    headers: &HeaderMap,
    kind: &str,
    values: &[Value],
) -> Result<Value, BusinessError> {
    executor
        .execute_plan(BenefitsPlanExecuteRequest {
            host: "acme.example.test",
            holding_slug: "acme",
            headers,
            kind,
            values,
        })
        .await
}

async fn plan_version(pool: &DatabasePool) -> i64 {
    sqlx::query_scalar::<_, i64>("SELECT version FROM benefit_plans WHERE id='plan-1'")
        .fetch_one(pool.raw())
        .await
        .unwrap()
}

#[tokio::test]
async fn plan_execute_runs_reads_guards_writes_and_locks_against_postgres() {
    fixture::with_database(4, |pool| async move {
        setup(&pool).await;
        let executor = PgBenefitsPlanExecutor::new(pool.clone());
        let headers = HeaderMap::new();

        let read = run(
            &executor,
            &headers,
            "benefits_rd_exec_metric_published_plans_open",
            &[json!("company")],
        )
        .await
        .unwrap();
        assert_eq!(read[0]["label"], json!("Published plans"));
        assert_eq!(read[0]["value"], json!("1"));

        let guard = run(
            &executor,
            &headers,
            "benefits_guard_attachment_plan_version",
            &[json!("plan-1"), json!("company"), json!(1)],
        )
        .await
        .unwrap();
        assert_eq!(guard, json!([{"allowed": true}]));

        let foreign = run(
            &executor,
            &headers,
            "benefits_guard_attachment_plan_version",
            &[json!("plan-1"), json!("foreign-co"), json!(1)],
        )
        .await
        .unwrap();
        assert_eq!(foreign, json!([{"allowed": false}]));

        let stale = run(
            &executor,
            &headers,
            "benefits_guard_attachment_plan_version",
            &[json!("plan-1"), json!("company"), json!(99)],
        )
        .await
        .unwrap();
        assert_eq!(stale, json!([{"allowed": false}]));

        let count_guard = run(
            &executor,
            &headers,
            "benefits_guard_payroll_input_count",
            &[
                json!("engagement-1"),
                json!("THB"),
                json!("2026-12-31"),
                json!("2026-01-01"),
                json!(1),
            ],
        )
        .await
        .unwrap();
        assert_eq!(count_guard, json!([{"allowed": true}]));

        let wrong_count = run(
            &executor,
            &headers,
            "benefits_guard_payroll_input_count",
            &[
                json!("engagement-1"),
                json!("THB"),
                json!("2026-12-31"),
                json!("2026-01-01"),
                json!(2),
            ],
        )
        .await
        .unwrap();
        assert_eq!(wrong_count, json!([{"allowed": false}]));

        let dependent_guard = run(
            &executor,
            &headers,
            "benefits_guard_attachment_dependent_version",
            &[json!("dependent-1"), json!("company"), json!(1)],
        )
        .await
        .unwrap();
        assert_eq!(dependent_guard, json!([{"allowed": true}]));

        let dependent_foreign = run(
            &executor,
            &headers,
            "benefits_guard_attachment_dependent_version",
            &[json!("dependent-1"), json!("foreign-co"), json!(1)],
        )
        .await
        .unwrap();
        assert_eq!(dependent_foreign, json!([{"allowed": false}]));

        let election_guard = run(
            &executor,
            &headers,
            "benefits_guard_attachment_election_version",
            &[json!("election-1"), json!("company"), json!(1)],
        )
        .await
        .unwrap();
        assert_eq!(election_guard, json!([{"allowed": true}]));

        let mut file_source_binds = vec![json!("plan-1"), json!("company"), json!("x")];
        file_source_binds.resize(22, Value::Null);
        let file_source_guard = run(
            &executor,
            &headers,
            "benefits_guard_file_source_plan_manage_self_noauth_nohr",
            &file_source_binds,
        )
        .await
        .unwrap();
        assert_eq!(file_source_guard, json!([{"allowed": false}]));

        let foreign_read = run(
            &executor,
            &headers,
            "benefits_rd_exec_metric_published_plans_open",
            &[json!("foreign-co")],
        )
        .await
        .unwrap();
        assert_eq!(foreign_read[0]["label"], json!("Published plans"));
        assert_eq!(foreign_read[0]["value"], json!("0"));

        let mut eng_values = vec![Value::Null; 26];
        eng_values.push(json!("FALSE"));
        let eng_read = run(
            &executor,
            &headers,
            "benefits_rd_workspace_record_eng_perm_rev_noauth_nohr",
            &eng_values,
        )
        .await
        .unwrap();
        assert_eq!(eng_read, json!([{"allowed": false}]));

        let written = run(
            &executor,
            &headers,
            "benefits_write_attachment_version_step_plan",
            &[json!(1_700_000_000_000_i64), json!("plan-1"), json!(1)],
        )
        .await
        .unwrap();
        assert_eq!(written, json!({"affected": 1}));
        assert_eq!(plan_version(&pool).await, 2);

        let replay = run(
            &executor,
            &headers,
            "benefits_write_attachment_version_step_plan",
            &[json!(1_700_000_000_001_i64), json!("plan-1"), json!(1)],
        )
        .await
        .unwrap();
        assert_eq!(replay, json!({"affected": 0}));
        assert_eq!(plan_version(&pool).await, 2);

        let missing = run(
            &executor,
            &headers,
            "benefits_write_attachment_version_step_plan",
            &[json!(1_700_000_000_002_i64), json!("plan-missing"), json!(1)],
        )
        .await
        .unwrap();
        assert_eq!(missing, json!({"affected": 0}));

        let locked = run(
            &executor,
            &headers,
            "benefits_lk_package_obligations_share",
            &[],
        )
        .await
        .unwrap();
        assert_eq!(locked, json!({"affected": 0}));

        for lock_kind in [
            "benefits_lk_people_package_obligations_share",
            "benefits_lk_source_read_share_row_exclusive",
        ] {
            let locked = run(&executor, &headers, lock_kind, &[]).await.unwrap();
            assert_eq!(locked, json!({"affected": 0}), "{lock_kind}");
        }

        let dependent_written = run(
            &executor,
            &headers,
            "benefits_write_attachment_version_step_dependent",
            &[json!(1_700_000_000_010_i64), json!("dependent-1"), json!(1)],
        )
        .await
        .unwrap();
        assert_eq!(dependent_written, json!({"affected": 1}));
        let dependent_version = sqlx::query_scalar::<_, i64>(
            "SELECT version FROM benefit_dependents WHERE id='dependent-1'",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(dependent_version, 2);

        let dependent_replay = run(
            &executor,
            &headers,
            "benefits_write_attachment_version_step_dependent",
            &[json!(1_700_000_000_011_i64), json!("dependent-1"), json!(1)],
        )
        .await
        .unwrap();
        assert_eq!(dependent_replay, json!({"affected": 0}));

        let election_written = run(
            &executor,
            &headers,
            "benefits_write_attachment_version_step_election",
            &[json!(1_700_000_000_020_i64), json!("election-1"), json!(1)],
        )
        .await
        .unwrap();
        assert_eq!(election_written, json!({"affected": 1}));
        let election_version = sqlx::query_scalar::<_, i64>(
            "SELECT version FROM benefit_elections WHERE id='election-1'",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(election_version, 2);

        let mut connection = pool.raw().acquire().await.unwrap();
        let refused = execute_plan_statement(
            &mut connection,
            "benefits_lk_package_obligations_share",
            &[],
        )
        .await
        .unwrap_err();
        assert_eq!(refused.code, transaction_required().code);

        let mut tx = connection.begin().await.unwrap();
        let in_tx = execute_plan_statement(
            &mut tx,
            "benefits_lk_package_obligations_share",
            &[],
        )
        .await
        .unwrap();
        assert_eq!(in_tx, json!({"affected": 0}));
        let bumped = execute_plan_statement(
            &mut tx,
            "benefits_write_attachment_version_step_plan",
            &[json!(1_700_000_000_003_i64), json!("plan-1"), json!(2)],
        )
        .await
        .unwrap();
        assert_eq!(bumped, json!({"affected": 1}));
        tx.rollback().await.unwrap();
        assert_eq!(plan_version(&pool).await, 2);
    })
    .await;
}
