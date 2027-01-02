#![allow(dead_code)]
#[path = "../../support/finance/review-composition.rs"]
mod review;

use erpx_finance_server::public::finance_starter_command::{
    FinanceStarterInput, FinanceStarterResult, StarterCommandActor, StarterCommandFacts,
    StarterOrganizationPort, create_finance_starter, lock_finance_starter_command_sources,
};
use erpx_platform_composition::finance_starter_command::PgStarterOrganization;
use erpx_platform_runtime_server::public::postgres::{DatabasePool, PgTransactionError};
use erpx_platform_shared_server::public::{BusinessError, Clock as _, CommandKey};
use sqlx::Connection as _;

fn lease() {
    assert!(
        std::env::var("ERPX_TEST_ADMIN_URL").is_ok_and(|url| !url.trim().is_empty()),
        "leased PostgreSQL required: ERPX_TEST_ADMIN_URL must be set"
    );
}

fn actor() -> StarterCommandActor {
    StarterCommandActor {
        user_id: "fixture-a".to_owned(),
        assignment_id: "finance-fixture-a".to_owned(),
        role: "custom_finance_review".to_owned(),
        authority: None,
        iam: None,
        company_id: "company".to_owned(),
        branch_id: None,
        department_id: None,
    }
}

fn input(dimensions: bool) -> FinanceStarterInput {
    FinanceStarterInput {
        expected_version: 0,
        preset: "thai_services_v1".to_owned(),
        name: "Starter Books".to_owned(),
        first_month: "2026-01".to_owned(),
        organization_dimensions: Some(dimensions),
        reason: "Opening the Company books for January".to_owned(),
    }
}

async fn seed(pool: &DatabasePool) {
    sqlx::raw_sql(
        "INSERT INTO organization_nodes(id,kind,slug,display_name,parent_id,company_id,branch_id,status)VALUES('starter-branch','branch','starter-branch','Starter Branch','company','company','starter-branch','active'),('starter-department','department','starter-department','Starter Department','starter-branch','company','starter-branch','active')",
    )
    .execute(pool.raw())
    .await
    .unwrap();
}

fn safe_code(error: &PgTransactionError<BusinessError>) -> &str {
    match error {
        PgTransactionError::Business(error) => &error.code,
        PgTransactionError::Persistence(_) => "PERSISTENCE",
    }
}

async fn run(p: &review::Prepared, dimensions: bool, key: &str) -> FinanceStarterResult {
    seed(&p.pool).await;
    let actor = actor();
    let facts = StarterCommandFacts {
        has_write_permission: true,
        company_scoped: true,
        purchased: true,
        enforcement_disabled: false,
    };
    let command = CommandKey::new(key).unwrap();
    let input = input(dimensions);
    let organization = PgStarterOrganization;
    let now = p.system.scenario.clock.now().get();
    let mut connection = p.pool.raw().acquire().await.unwrap();
    let mut tx = connection
        .begin_with("BEGIN ISOLATION LEVEL SERIALIZABLE")
        .await
        .unwrap();
    lock_finance_starter_command_sources(&mut *tx).await.unwrap();
    let scale: Option<i64> = sqlx::query_scalar(
        "SELECT scale::bigint FROM company_currency_scales WHERE company_id=$1 AND currency=$2",
    )
    .bind("company")
    .bind("THB")
    .fetch_optional(&mut *tx)
    .await
    .unwrap_or_else(|_| panic!("starter_stage_scale"));
    assert!(matches!(scale, None | Some(2)), "starter_stage_scale");
    let locked = organization
        .lock_company(&mut *tx, "company")
        .await
        .unwrap_or_else(|error| panic!("starter_stage_lock_company:{}", safe_code(&error)));
    assert!(locked, "starter_stage_lock_company");
    let absent: bool = sqlx::query_scalar(
        "SELECT NOT EXISTS(SELECT 1 FROM finance_charts WHERE company_id=$1)",
    )
    .bind("company")
    .fetch_one(&mut *tx)
    .await
    .unwrap_or_else(|_| panic!("starter_stage_chart_absent"));
    assert!(absent, "starter_stage_chart_absent");
    let overlap: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM finance_periods WHERE company_id=$1 AND start_date<=$2 AND end_date>=$3)",
    )
    .bind("company")
    .bind("2026-01-31")
    .bind("2026-01-01")
    .fetch_one(&mut *tx)
    .await
    .unwrap_or_else(|_| panic!("starter_stage_overlapping_period"));
    assert!(!overlap, "starter_stage_overlapping_period");
    if dimensions {
        let nodes = organization
            .organization_nodes(&mut *tx, "company")
            .await
            .unwrap_or_else(|error| {
                panic!("starter_stage_organization_nodes:{}", safe_code(&error))
            });
        assert_eq!(nodes.len(), 2, "starter_stage_organization_nodes");
        assert!(
            nodes.iter().any(|node| node.kind == "branch")
                && nodes.iter().any(|node| node.kind == "department"),
            "starter_stage_organization_nodes"
        );
    }
    let result = match create_finance_starter(
        &mut *tx,
        &actor,
        &facts,
        &organization,
        &command,
        &input,
        now,
    )
    .await
    {
        Ok(result) => result,
        Err(error) => panic!("starter_stage_owner_create:{}", safe_code(&error)),
    };
    tx.commit().await.unwrap();
    result
}

fn check(result: &FinanceStarterResult) {
    assert_eq!(result.id, "starter-chart-company");
    assert_eq!(result.period_id, "starter-period-company-2026-01");
    assert_eq!(result.currency, "THB");
    assert_eq!(result.preset, "thai_services_v1");
    assert_eq!(result.version, 1);
    assert_eq!(result.account_count, 23);
    assert!(result.policy_review_required);
}

async fn assert_preset(p: &review::Prepared, key: &str) {
    let pool = p.pool.raw();
    let chart: (String, String, String) = sqlx::query_as(
        "SELECT name,base_currency,accounting_basis FROM finance_charts WHERE id='starter-chart-company' AND company_id='company'",
    )
    .fetch_one(pool)
    .await
    .unwrap();
    assert_eq!(
        chart,
        (
            "Starter Books".to_owned(),
            "THB".to_owned(),
            "Company policy pending review".to_owned(),
        )
    );
    let period: (String, String, String) = sqlx::query_as(
        "SELECT name,start_date,end_date FROM finance_periods WHERE id='starter-period-company-2026-01' AND company_id='company'",
    )
    .fetch_one(pool)
    .await
    .unwrap();
    assert_eq!(
        period,
        (
            "2026-01".to_owned(),
            "2026-01-01".to_owned(),
            "2026-01-31".to_owned(),
        )
    );
    let accounts: Vec<(String, i64)> = sqlx::query_as(
        "SELECT code,is_control::bigint FROM finance_accounts WHERE company_id='company' AND chart_id='starter-chart-company' ORDER BY code",
    )
    .fetch_all(pool)
    .await
    .unwrap();
    assert_eq!(accounts.len(), 23);
    let expected: Vec<(String, i64)> = [
        ("1100", 1),
        ("1200", 1),
        ("1400", 0),
        ("1500", 0),
        ("1590", 0),
        ("1600", 0),
        ("1690", 0),
        ("2100", 1),
        ("2200", 0),
        ("2300", 0),
        ("2400", 0),
        ("2500", 0),
        ("3100", 0),
        ("3200", 0),
        ("3990", 0),
        ("4100", 0),
        ("5100", 0),
        ("5200", 0),
        ("5300", 0),
        ("7100", 0),
        ("7200", 0),
        ("7300", 0),
        ("7400", 0),
    ]
    .iter()
    .map(|(code, control)| (code.to_string(), *control))
    .collect();
    assert_eq!(accounts, expected);
    let expected_actor = actor();
    let receipt: (String, String) = sqlx::query_as(
        "SELECT operation,actor_id FROM command_receipts WHERE command_id=$1",
    )
    .bind(key)
    .fetch_one(pool)
    .await
    .unwrap();
    assert_eq!(receipt.0, "finance.starter.create");
    assert_eq!(receipt.1, expected_actor.user_id);
    let identity: (String, String) = sqlx::query_as(
        "SELECT actor_id,assignment_id FROM audit_events WHERE command_id=$1",
    )
    .bind(key)
    .fetch_one(pool)
    .await
    .unwrap();
    assert_eq!(identity.0, expected_actor.user_id);
    assert_eq!(identity.1, expected_actor.assignment_id);
}

#[tokio::test]
async fn starter_with_dimensions_seeds_branch_and_department_rows() {
    lease();
    review::account::with_system(|system| async move {
        let p = review::setup_without_finance_references(system).await;
        let result = run(&p, true, "starter-org-dims-0001").await;
        check(&result);
        assert_preset(&p, "starter-org-dims-0001").await;
        let definitions: Vec<(String, String, String, i64)> = sqlx::query_as(
            "SELECT id,code,name,required FROM finance_dimension_definitions WHERE company_id='company' ORDER BY code",
        )
        .fetch_all(p.pool.raw())
        .await
        .unwrap();
        assert_eq!(
            definitions,
            vec![
                (
                    "starter-company-branch".to_owned(),
                    "branch".to_owned(),
                    "Branch".to_owned(),
                    0,
                ),
                (
                    "starter-company-department".to_owned(),
                    "department".to_owned(),
                    "Department".to_owned(),
                    0,
                ),
            ]
        );
        let values: Vec<(String, String, String, String)> = sqlx::query_as(
            "SELECT id,dimension_id,code,name FROM finance_dimension_values WHERE company_id='company' ORDER BY dimension_id,code",
        )
        .fetch_all(p.pool.raw())
        .await
        .unwrap();
        assert_eq!(
            values,
            vec![
                (
                    "starter-company-branch-starter-branch".to_owned(),
                    "starter-company-branch".to_owned(),
                    "starter-branch".to_owned(),
                    "Starter Branch".to_owned(),
                ),
                (
                    "starter-company-department-starter-department".to_owned(),
                    "starter-company-department".to_owned(),
                    "starter-department".to_owned(),
                    "Starter Department".to_owned(),
                ),
            ]
        );
    })
    .await;
}

#[tokio::test]
async fn starter_without_dimensions_seeds_no_dimension_rows() {
    lease();
    review::account::with_system(|system| async move {
        let p = review::setup_without_finance_references(system).await;
        let result = run(&p, false, "starter-org-plain-0001").await;
        check(&result);
        assert_preset(&p, "starter-org-plain-0001").await;
        let nodes: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM organization_nodes WHERE company_id='company' AND kind IN ('branch','department') AND status='active'",
        )
        .fetch_one(p.pool.raw())
        .await
        .unwrap();
        assert_eq!(nodes, 2);
        let definitions: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM finance_dimension_definitions WHERE company_id='company'",
        )
        .fetch_one(p.pool.raw())
        .await
        .unwrap();
        assert_eq!(definitions, 0);
        let values: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM finance_dimension_values WHERE company_id='company'",
        )
        .fetch_one(p.pool.raw())
        .await
        .unwrap();
        assert_eq!(values, 0);
    })
    .await;
}
