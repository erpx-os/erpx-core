#![allow(dead_code)]
#[path = "support.rs"]
mod fixture;

use erpx_finance_server::public::finance_statement_package::{
    DecideStatementPackageParams, DecidedStatementResult, FinanceStatementPackageActor,
    FinanceStatementPackageFacts, PreparedStatementResult, ReportingDecisionInput,
    StatementPackageInput, decide_statement_package, lock_finance_statement_package_command_sources,
    prepare_statement_package,
};
use erpx_finance_server::public::finance_year_closing_command::{
    DecideYearClosing, FinanceYearClosingCommandActor, FinanceYearClosingCommandFacts,
    PreparedYearClosingResult, DecidedYearClosingResult,
    ReportingDecisionInput as YearDecisionInput, YearClosingInput, decide_year_closing,
    lock_finance_year_closing_command_sources, prepare_year_closing,
};
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, MigrationTrack, PgTransactionError, load_migrations, migrate_database,
};
use erpx_platform_shared_server::public::{BusinessError, CommandKey, FailureKind};
use serde_json::Value;
use sha2::{Digest, Sha256};
use sqlx::Connection;

type Error = PgTransactionError<BusinessError>;
type Pool = DatabasePool;

const REASON: &str = "Prepared for the annual reporting review";

fn sha256_hex(text: &str) -> String {
    Sha256::digest(text.as_bytes())
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

fn error_code(error: &Error) -> &'static str {
    match error {
        PgTransactionError::Business(error) => error.code,
        PgTransactionError::Persistence(_) => "PERSISTENCE",
    }
}

fn maker() -> FinanceStatementPackageActor {
    FinanceStatementPackageActor {
        user_id: "maker-1".to_owned(),
        assignment_id: "assign-maker".to_owned(),
        role: "finance_maker".to_owned(),
        authority: None,
        iam: None,
        company_id: "co".to_owned(),
        branch_id: None,
        department_id: None,
        person_user_ids: Vec::new(),
    }
}

fn checker() -> FinanceStatementPackageActor {
    FinanceStatementPackageActor {
        user_id: "checker-1".to_owned(),
        assignment_id: "assign-checker".to_owned(),
        role: "finance_checker".to_owned(),
        authority: None,
        iam: None,
        company_id: "co".to_owned(),
        branch_id: None,
        department_id: None,
        person_user_ids: Vec::new(),
    }
}

fn write_facts() -> FinanceStatementPackageFacts {
    FinanceStatementPackageFacts {
        has_write_permission: true,
        has_approve_permission: false,
        purchased: true,
        enforcement_disabled: false,
    }
}

fn approve_facts() -> FinanceStatementPackageFacts {
    FinanceStatementPackageFacts {
        has_write_permission: false,
        has_approve_permission: true,
        purchased: true,
        enforcement_disabled: false,
    }
}

fn input(reason: &str) -> StatementPackageInput {
    let value = serde_json::json!({
        "chartId": "ch-1",
        "startDate": "2026-01-01",
        "endDate": "2026-12-31",
        "comparativeStartDate": "2025-01-01",
        "comparativeEndDate": "2025-12-31",
        "presentation": [
            {"accountId": "acc-cash", "line": "cash_equivalents"},
            {"accountId": "acc-capital", "line": "paid_in_capital"},
            {"accountId": "acc-revenue", "line": "sales_revenue"},
            {"accountId": "acc-expense", "line": "administrative_expenses"}
        ],
        "notes": {
            "basis": "Basis of preparation note text",
            "policies": "Significant accounting policies text",
            "going_concern": "Going concern assessment text",
            "judgments": "Material judgments and estimates text",
            "disclosures": "Account disclosures and commitments text"
        },
        "reason": reason
    })
    ;
    serde_json::from_value(value).unwrap()
}

async fn seed(pool: &Pool) {
    let root =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../migrations/postgres");
    let files = load_migrations(root, MigrationTrack::HoldingWrite)
        .await
        .unwrap();
    migrate_database(pool, MigrationTrack::HoldingWrite, &files)
        .await
        .unwrap();
    sqlx::raw_sql(
        "INSERT INTO organization_nodes(id,kind,slug,display_name,parent_id,company_id,branch_id,status,hierarchy_revision) VALUES \
         ('co','company','co','Acme Co',NULL,'co',NULL,'active',1); \
         INSERT INTO finance_charts(id,company_id,name,base_currency,accounting_basis,status,created_by,created_at,updated_at) VALUES \
         ('ch-1','co','Main','THB','accrual','active','maker-1',0,0); \
         INSERT INTO finance_accounts(id,chart_id,company_id,code,name,category,currency,control_kind,status,created_at,updated_at) VALUES \
         ('acc-cash','ch-1','co','100','Cash','asset','THB','none','active',0,0), \
         ('acc-capital','ch-1','co','300','Paid-in capital','equity','THB','none','active',0,0), \
         ('acc-revenue','ch-1','co','400','Sales revenue','revenue','THB','none','active',0,0), \
         ('acc-expense','ch-1','co','500','Administrative expenses','expense','THB','none','active',0,0); \
         INSERT INTO finance_accounting_profiles(id,company_id,statutory_chart_id,standard,fiscal_start_month,effective_date,eligibility_evidence,policy_evidence,tax_basis,inventory_policy,depreciation_policy,status,version,prepared_by,reviewed_by,created_at) VALUES \
         ('prof-1','co','ch-1','TFRS for NPAEs',1,'2025-01-01','eligible-evidence','policy-evidence','current_tax','moving_average','straight_line','approved',1,'profile-maker','profile-checker',0); \
         INSERT INTO finance_periods(id,company_id,name,start_date,end_date,created_at) VALUES \
         ('per-2025','co','2025','2025-01-01','2025-12-31',0), \
         ('per-2026','co','2026','2026-01-01','2026-12-31',0); \
         INSERT INTO finance_journals(id,company_id,chart_id,period_id,journal_number,entry_date,currency,fx_rate_micros,source_type,source_id,status,created_by,posted_by,posted_at,created_at,updated_at) VALUES \
         ('jrn-2025','co','ch-1','per-2025','J-2025-1','2025-06-01','THB',1000000,'manual',NULL,'posted','maker-1','maker-1',1,1,1), \
         ('jrn-2026','co','ch-1','per-2026','J-2026-1','2026-06-01','THB',1000000,'invoice','inv-2026-1','posted','maker-1','maker-1',1,1,1); \
         INSERT INTO finance_journal_lines(id,journal_id,account_id,debit_minor,credit_minor,base_debit_minor,base_credit_minor,ordinal) VALUES \
         ('ln-2025-1','jrn-2025','acc-cash',10000,0,10000,0,0), \
         ('ln-2025-2','jrn-2025','acc-capital',0,10000,0,10000,1), \
         ('ln-2026-1','jrn-2026','acc-cash',5000,0,5000,0,0), \
         ('ln-2026-2','jrn-2026','acc-expense',2000,0,2000,0,1), \
         ('ln-2026-3','jrn-2026','acc-revenue',0,7000,0,7000,2)",
    )
    .execute(pool.raw())
    .await
    .unwrap();
    let mut conn = pool.raw().acquire().await.unwrap();
    let revision: i64 =
        sqlx::query_scalar("SELECT revision FROM finance_reporting_revisions WHERE chart_id='ch-1'")
            .fetch_one(&mut *conn)
            .await
            .unwrap();
    assert_eq!(revision, 12);
}

async fn prepare_once(
    pool: &Pool,
    key: &CommandKey,
    actor: &FinanceStatementPackageActor,
    value: &StatementPackageInput,
) -> Result<PreparedStatementResult, Error> {
    let mut conn = pool.raw().acquire().await.unwrap();
    let mut tx = conn
        .begin_with("BEGIN ISOLATION LEVEL SERIALIZABLE")
        .await
        .unwrap();
    lock_finance_statement_package_command_sources(&mut tx).await?;
    let result = prepare_statement_package(&mut tx, actor, &write_facts(), key, value, 10).await;
    match result {
        Ok(result) => {
            tx.commit().await.unwrap();
            Ok(result)
        }
        Err(error) => {
            tx.rollback().await.unwrap();
            Err(error)
        }
    }
}

async fn decide_once(
    pool: &Pool,
    key: &CommandKey,
    actor: &FinanceStatementPackageActor,
    facts: &FinanceStatementPackageFacts,
    package_id: &str,
    action: &str,
    value: &ReportingDecisionInput,
) -> Result<DecidedStatementResult, Error> {
    let mut conn = pool.raw().acquire().await.unwrap();
    let mut tx = conn
        .begin_with("BEGIN ISOLATION LEVEL SERIALIZABLE")
        .await
        .unwrap();
    lock_finance_statement_package_command_sources(&mut tx).await?;
    let result = decide_statement_package(DecideStatementPackageParams {
        c: &mut tx,
        actor,
        facts,
        command: key,
        package_id,
        action,
        input: value,
        now: 20,
    })
    .await;
    match result {
        Ok(result) => {
            tx.commit().await.unwrap();
            Ok(result)
        }
        Err(error) => {
            tx.rollback().await.unwrap();
            Err(error)
        }
    }
}

async fn package_row(pool: &Pool, id: &str) -> Value {
    let mut conn = pool.raw().acquire().await.unwrap();
    sqlx::query_scalar("SELECT to_jsonb(p) FROM finance_statement_packages p WHERE id=$1")
        .bind(id)
        .fetch_one(&mut *conn)
        .await
        .unwrap()
}

async fn counts(pool: &Pool, key: &str) -> (i64, i64) {
    let mut conn = pool.raw().acquire().await.unwrap();
    let receipts: i64 =
        sqlx::query_scalar("SELECT count(*) FROM command_receipts WHERE command_id=$1")
            .bind(key)
            .fetch_one(&mut *conn)
            .await
            .unwrap();
    let packages: i64 =
        sqlx::query_scalar("SELECT count(*) FROM finance_statement_packages")
            .fetch_one(&mut *conn)
            .await
            .unwrap();
    (receipts, packages)
}

fn decision(expected_version: i64, reason: &str) -> ReportingDecisionInput {
    ReportingDecisionInput {
        expected_version,
        reason: reason.to_owned(),
    }
}

#[tokio::test]
async fn statement_package_prepare_issue_reject_replay_postgres() {
    fixture::with_database(4, |pool| async move {
        seed(&pool).await;
        let prepare_key = CommandKey::new("stmt-prepare-0001").unwrap();
        let prepared = prepare_once(&pool, &prepare_key, &maker(), &input(REASON))
            .await
            .unwrap();
        assert_eq!(prepared.id, "statement-package-stmt-prepare-0001");
        assert_eq!(prepared.status, "draft");
        assert_eq!(prepared.version, 1);
        assert_eq!(prepared.edition, 1);
        assert_eq!(prepared.source_fingerprint.len(), 64);
        assert_eq!(counts(&pool, prepare_key.as_str()).await, (1, 1));
        let draft = package_row(&pool, &prepared.id).await;
        assert_eq!(draft["status"], "draft");
        assert_eq!(draft["prepared_by"], "maker-1");
        assert_eq!(draft["source_fingerprint"], prepared.source_fingerprint);
        assert!(draft["export_html"].is_null());
        assert!(draft["export_sha256"].is_null());
        let replayed = prepare_once(&pool, &prepare_key, &maker(), &input(REASON))
            .await
            .unwrap();
        assert_eq!(replayed, prepared);
        assert_eq!(counts(&pool, prepare_key.as_str()).await, (1, 1));
        let mismatched = prepare_once(
            &pool,
            &prepare_key,
            &maker(),
            &input("A different preparation reason text"),
        )
        .await;
        assert_eq!(
            error_code(&mismatched.err().unwrap()),
            "IDEMPOTENCY_CONFLICT"
        );
        assert_eq!(counts(&pool, prepare_key.as_str()).await, (1, 1));
        let issue_key = CommandKey::new("stmt-issue-00001").unwrap();
        let same_preparer = decide_once(
            &pool,
            &issue_key,
            &maker(),
            &approve_facts(),
            &prepared.id,
            "issue",
            &decision(1, "Independent review completed here"),
        )
        .await;
        assert_eq!(
            error_code(&same_preparer.err().unwrap()),
            "INDEPENDENT_APPROVER_REQUIRED"
        );
        assert_eq!(counts(&pool, issue_key.as_str()).await, (0, 1));
        let draft = package_row(&pool, &prepared.id).await;
        assert_eq!(draft["status"], "draft");
        assert_eq!(draft["version"].as_i64(), Some(1));
        let issued = decide_once(
            &pool,
            &issue_key,
            &checker(),
            &approve_facts(),
            &prepared.id,
            "issue",
            &decision(1, "Independent review completed here"),
        )
        .await
        .unwrap();
        assert_eq!(issued.id, prepared.id);
        assert_eq!(issued.status, "issued");
        assert_eq!(issued.version, 2);
        assert_eq!(issued.edition, 1);
        let sha = issued.sha256.clone().unwrap();
        assert_eq!(sha.len(), 64);
        let row = package_row(&pool, &prepared.id).await;
        assert_eq!(row["status"], "issued");
        assert_eq!(row["version"].as_i64(), Some(2));
        assert_eq!(row["reviewed_by"], "checker-1");
        assert_eq!(row["review_reason"], "Independent review completed here");
        let persisted_html = row["export_html"].as_str().unwrap();
        assert_eq!(row["export_sha256"].as_str(), issued.sha256.as_deref());
        assert_eq!(sha256_hex(persisted_html), row["export_sha256"].as_str().unwrap());
        assert!(persisted_html.starts_with("<!doctype html>"));
        assert!(persisted_html.contains("Financial statements · Edition 1"));
        assert!(persisted_html.contains("150.00"));
        assert!(persisted_html.contains(&prepared.source_fingerprint));
        let snapshot: Value =
            serde_json::from_str(row["snapshot_json"].as_str().unwrap()).unwrap();
        assert_eq!(snapshot["standard"], "TFRS for NPAEs (revised 2022)");
        assert_eq!(snapshot["sourceFingerprint"], prepared.source_fingerprint);
        assert_eq!(snapshot["current"]["assetsMinor"].as_i64(), Some(15000));
        assert_eq!(snapshot["current"]["liabilitiesMinor"].as_i64(), Some(0));
        assert_eq!(snapshot["current"]["equityMinor"].as_i64(), Some(15000));
        assert_eq!(snapshot["current"]["profitMinor"].as_i64(), Some(5000));
        assert_eq!(snapshot["comparative"]["assetsMinor"].as_i64(), Some(10000));
        let replayed_issue = decide_once(
            &pool,
            &issue_key,
            &checker(),
            &approve_facts(),
            &prepared.id,
            "issue",
            &decision(1, "Independent review completed here"),
        )
        .await
        .unwrap();
        assert_eq!(replayed_issue, issued);
        assert_eq!(counts(&pool, issue_key.as_str()).await, (1, 1));
        let late_reject = decide_once(
            &pool,
            &CommandKey::new("stmt-reject-00002").unwrap(),
            &checker(),
            &approve_facts(),
            &prepared.id,
            "reject",
            &decision(2, "Late review attempt after issue"),
        )
        .await;
        assert_eq!(error_code(&late_reject.err().unwrap()), "VERSION_CONFLICT");
        let reread = package_row(&pool, &prepared.id).await;
        assert_eq!(reread["export_html"].as_str(), Some(persisted_html));
        assert_eq!(reread["export_sha256"].as_str(), Some(sha.as_str()));
        let second_key = CommandKey::new("stmt-prepare-0002").unwrap();
        let second = prepare_once(&pool, &second_key, &maker(), &input(REASON))
            .await
            .unwrap();
        assert_eq!(second.edition, 2);
        assert_eq!(second.status, "draft");
        let reject_key = CommandKey::new("stmt-reject-00001").unwrap();
        let rejected = decide_once(
            &pool,
            &reject_key,
            &checker(),
            &approve_facts(),
            &second.id,
            "reject",
            &decision(1, "Independent review rejected this draft"),
        )
        .await
        .unwrap();
        assert_eq!(rejected.status, "rejected");
        assert_eq!(rejected.version, 2);
        assert_eq!(rejected.edition, 2);
        assert!(rejected.sha256.is_none());
        let rejected_row = package_row(&pool, &second.id).await;
        assert_eq!(rejected_row["status"], "rejected");
        assert_eq!(rejected_row["reviewed_by"], "checker-1");
        assert!(rejected_row["export_html"].is_null());
        assert!(rejected_row["export_sha256"].is_null());
        let replayed_reject = decide_once(
            &pool,
            &reject_key,
            &checker(),
            &approve_facts(),
            &second.id,
            "reject",
            &decision(1, "Independent review rejected this draft"),
        )
        .await
        .unwrap();
        assert_eq!(replayed_reject, rejected);
        assert_eq!(counts(&pool, reject_key.as_str()).await, (1, 2));
    })
    .await;
}

fn yc_actor(user_id: &str, assignment_id: &str) -> FinanceYearClosingCommandActor {
    FinanceYearClosingCommandActor {
        user_id: user_id.to_owned(),
        assignment_id: assignment_id.to_owned(),
        role: "finance_maker".to_owned(),
        authority: None,
        iam: None,
        company_id: "co".to_owned(),
        branch_id: None,
        department_id: None,
        person_user_ids: Vec::new(),
    }
}

fn yc_write_facts() -> FinanceYearClosingCommandFacts {
    FinanceYearClosingCommandFacts {
        has_write_permission: true,
        has_approve_permission: false,
        purchased: true,
        enforcement_disabled: false,
    }
}

fn yc_approve_facts() -> FinanceYearClosingCommandFacts {
    FinanceYearClosingCommandFacts {
        has_write_permission: false,
        has_approve_permission: true,
        purchased: true,
        enforcement_disabled: false,
    }
}

fn yc_write_facts_disabled() -> FinanceYearClosingCommandFacts {
    FinanceYearClosingCommandFacts {
        purchased: false,
        enforcement_disabled: true,
        ..yc_write_facts()
    }
}

fn yc_approve_facts_disabled() -> FinanceYearClosingCommandFacts {
    FinanceYearClosingCommandFacts {
        purchased: false,
        enforcement_disabled: true,
        ..yc_approve_facts()
    }
}

fn yc_input(reason: &str) -> YearClosingInput {
    YearClosingInput {
        chart_id: "ch-1".to_owned(),
        start_date: "2026-01-01".to_owned(),
        end_date: "2026-12-31".to_owned(),
        period_id: "per-2026".to_owned(),
        retained_earnings_account_id: "acc-capital".to_owned(),
        reason: reason.to_owned(),
    }
}

async fn yc_prepare_once(
    pool: &Pool,
    key: &CommandKey,
    actor: &FinanceYearClosingCommandActor,
    facts: &FinanceYearClosingCommandFacts,
    value: &YearClosingInput,
) -> Result<PreparedYearClosingResult, Error> {
    let mut conn = pool.raw().acquire().await.unwrap();
    let mut tx = conn
        .begin_with("BEGIN ISOLATION LEVEL SERIALIZABLE")
        .await
        .unwrap();
    lock_finance_year_closing_command_sources(&mut tx).await?;
    let result = prepare_year_closing(&mut tx, actor, facts, key, value, 10).await;
    match result {
        Ok(result) => {
            tx.commit().await.unwrap();
            Ok(result)
        }
        Err(error) => {
            tx.rollback().await.unwrap();
            Err(error)
        }
    }
}

async fn yc_decide_once(
    pool: &Pool,
    key: &CommandKey,
    actor: &FinanceYearClosingCommandActor,
    facts: &FinanceYearClosingCommandFacts,
    closing_id: &str,
    action: &str,
    value: &YearDecisionInput,
) -> Result<DecidedYearClosingResult, Error> {
    let mut conn = pool.raw().acquire().await.unwrap();
    let mut tx = conn
        .begin_with("BEGIN ISOLATION LEVEL SERIALIZABLE")
        .await
        .unwrap();
    lock_finance_year_closing_command_sources(&mut tx).await?;
    let result = decide_year_closing(
        &mut tx,
        &DecideYearClosing {
            actor,
            facts,
            command: key,
            closing_id,
            action,
            input: value,
            now: 20,
        },
    )
    .await;
    match result {
        Ok(result) => {
            tx.commit().await.unwrap();
            Ok(result)
        }
        Err(error) => {
            tx.rollback().await.unwrap();
            Err(error)
        }
    }
}

async fn closing_row(pool: &Pool, id: &str) -> Value {
    let mut conn = pool.raw().acquire().await.unwrap();
    sqlx::query_scalar("SELECT to_jsonb(c) FROM finance_year_closings c WHERE id=$1")
        .bind(id)
        .fetch_one(&mut *conn)
        .await
        .unwrap()
}

async fn fiscal_journal_count(pool: &Pool) -> i64 {
    let mut conn = pool.raw().acquire().await.unwrap();
    sqlx::query_scalar("SELECT count(*) FROM finance_journals WHERE source_type='fiscal_close'")
        .fetch_one(&mut *conn)
        .await
        .unwrap()
}

fn yc_decision(expected_version: i64, reason: &str) -> YearDecisionInput {
    YearDecisionInput {
        expected_version,
        reason: reason.to_owned(),
    }
}

#[tokio::test]
async fn year_closing_prepare_post_replay_postgres() {
    fixture::with_database(4, |pool| async move {
        seed(&pool).await;
        let mut conn = pool.raw().acquire().await.unwrap();
        let manual_null: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM finance_journals WHERE source_type='manual' AND source_id IS NULL",
        )
        .fetch_one(&mut *conn)
        .await
        .unwrap();
        assert_eq!(manual_null, 1);
        sqlx::query(
            "INSERT INTO company_fx_rates(id,company_id,currency,effective_date,currency_per_usd,confirmed_by,confirmed_at,note) VALUES('fx-thb-1','co','THB','2026-01-01',36,'maker-1',1,'')",
        )
        .execute(&mut *conn)
        .await
        .unwrap();
        drop(conn);
        let reason = "Fiscal year closing preparation evidence";
        let maker_actor = yc_actor("maker-1", "assign-maker");
        let checker_actor = yc_actor("checker-1", "assign-checker");
        let denied = yc_prepare_once(
            &pool,
            &CommandKey::new("year-prepare-0901").unwrap(),
            &maker_actor,
            &yc_approve_facts(),
            &yc_input(reason),
        )
        .await;
        assert_eq!(error_code(&denied.err().unwrap()), "PERMISSION_REQUIRED");
        let prepare_key = CommandKey::new("year-prepare-0001").unwrap();
        let prepared = yc_prepare_once(
            &pool,
            &prepare_key,
            &maker_actor,
            &yc_write_facts(),
            &yc_input(reason),
        )
        .await
        .unwrap();
        assert_eq!(prepared.id, "year-closing-year-prepare-0001");
        assert_eq!(prepared.status, "draft");
        assert_eq!(prepared.version, 1);
        assert_eq!(prepared.profit_minor, 5000);
        assert_eq!(prepared.source_fingerprint.len(), 64);
        let draft = closing_row(&pool, &prepared.id).await;
        assert_eq!(draft["status"], "draft");
        assert_eq!(draft["profit_minor"].as_i64(), Some(5000));
        assert_eq!(draft["prepared_by"], "maker-1");
        assert!(draft["journal_id"].is_null());
        let replayed = yc_prepare_once(
            &pool,
            &prepare_key,
            &maker_actor,
            &yc_write_facts(),
            &yc_input(reason),
        )
        .await
        .unwrap();
        assert_eq!(replayed.id, prepared.id);
        assert_eq!(replayed.status, prepared.status);
        assert_eq!(replayed.version, prepared.version);
        assert_eq!(replayed.profit_minor, prepared.profit_minor);
        assert_eq!(replayed.source_fingerprint, prepared.source_fingerprint);
        let mismatched = yc_prepare_once(
            &pool,
            &prepare_key,
            &maker_actor,
            &yc_write_facts(),
            &yc_input("A different closing preparation reason"),
        )
        .await;
        assert_eq!(
            error_code(&mismatched.err().unwrap()),
            "IDEMPOTENCY_CONFLICT"
        );
        let duplicate = yc_prepare_once(
            &pool,
            &CommandKey::new("year-prepare-0002").unwrap(),
            &maker_actor,
            &yc_write_facts(),
            &yc_input(reason),
        )
        .await;
        assert_eq!(
            error_code(&duplicate.err().unwrap()),
            "FISCAL_CLOSING_EXISTS"
        );
        let post_reason = "Independent review posted the fiscal closing";
        let same_preparer = yc_decide_once(
            &pool,
            &CommandKey::new("year-post-0000001").unwrap(),
            &maker_actor,
            &yc_approve_facts(),
            &prepared.id,
            "post",
            &yc_decision(1, post_reason),
        )
        .await;
        assert_eq!(
            error_code(&same_preparer.err().unwrap()),
            "INDEPENDENT_APPROVER_REQUIRED"
        );
        assert_eq!(fiscal_journal_count(&pool).await, 0);
        let stale = yc_decide_once(
            &pool,
            &CommandKey::new("year-post-0000002").unwrap(),
            &checker_actor,
            &yc_approve_facts(),
            &prepared.id,
            "post",
            &yc_decision(2, post_reason),
        )
        .await;
        assert_eq!(error_code(&stale.err().unwrap()), "VERSION_CONFLICT");
        assert_eq!(closing_row(&pool, &prepared.id).await["status"], "draft");
        let post_key = CommandKey::new("year-post-0000003").unwrap();
        let posted = yc_decide_once(
            &pool,
            &post_key,
            &checker_actor,
            &yc_approve_facts(),
            &prepared.id,
            "post",
            &yc_decision(1, post_reason),
        )
        .await
        .unwrap();
        assert_eq!(posted.id, prepared.id);
        assert_eq!(posted.status, "posted");
        assert_eq!(posted.version, 2);
        assert_eq!(posted.profit_minor, 5000);
        assert_eq!(posted.journal_id.as_deref(), Some("journal-year-post-0000003"));
        let row = closing_row(&pool, &prepared.id).await;
        assert_eq!(row["status"], "posted");
        assert_eq!(row["version"].as_i64(), Some(2));
        assert_eq!(row["reviewed_by"], "checker-1");
        assert_eq!(row["journal_id"], "journal-year-post-0000003");
        let mut conn = pool.raw().acquire().await.unwrap();
        let journal: Value = sqlx::query_scalar(
            "SELECT to_jsonb(j) FROM finance_journals j WHERE id=$1",
        )
        .bind(posted.journal_id.as_deref().unwrap())
        .fetch_one(&mut *conn)
        .await
        .unwrap();
        assert_eq!(journal["status"], "posted");
        assert_eq!(journal["source_type"], "fiscal_close");
        assert_eq!(journal["source_id"], prepared.id);
        assert_eq!(journal["period_id"], "per-2026");
        assert_eq!(journal["entry_date"], "2026-12-31");
        let lines: Vec<(String, i64, i64)> = sqlx::query_as(
            "SELECT account_id,debit_minor,credit_minor FROM finance_journal_lines WHERE journal_id=$1 ORDER BY ordinal",
        )
        .bind(posted.journal_id.as_deref().unwrap())
        .fetch_all(&mut *conn)
        .await
        .unwrap();
        assert_eq!(
            lines,
            vec![
                ("acc-revenue".to_owned(), 7000, 0),
                ("acc-expense".to_owned(), 0, 2000),
                ("acc-capital".to_owned(), 0, 5000),
            ]
        );
        let (debits, credits): (i64, i64) = sqlx::query_as(
            "SELECT COALESCE(SUM(debit_minor),0)::bigint,COALESCE(SUM(credit_minor),0)::bigint FROM finance_journal_lines WHERE journal_id=$1",
        )
        .bind(posted.journal_id.as_deref().unwrap())
        .fetch_one(&mut *conn)
        .await
        .unwrap();
        assert_eq!((debits, credits), (7000, 7000));
        drop(conn);
        assert_eq!(fiscal_journal_count(&pool).await, 1);
        let replayed_post = yc_decide_once(
            &pool,
            &post_key,
            &checker_actor,
            &yc_approve_facts(),
            &prepared.id,
            "post",
            &yc_decision(1, post_reason),
        )
        .await
        .unwrap();
        assert_eq!(replayed_post.id, posted.id);
        assert_eq!(replayed_post.status, posted.status);
        assert_eq!(replayed_post.version, posted.version);
        assert_eq!(replayed_post.profit_minor, posted.profit_minor);
        assert_eq!(replayed_post.journal_id, posted.journal_id);
        assert_eq!(fiscal_journal_count(&pool).await, 1);
        let second_post = yc_decide_once(
            &pool,
            &CommandKey::new("year-post-0000004").unwrap(),
            &checker_actor,
            &yc_approve_facts(),
            &prepared.id,
            "post",
            &yc_decision(2, post_reason),
        )
        .await;
        assert_eq!(error_code(&second_post.err().unwrap()), "VERSION_CONFLICT");
        assert_eq!(fiscal_journal_count(&pool).await, 1);
        let final_row = closing_row(&pool, &prepared.id).await;
        assert_eq!(final_row["status"], "posted");
        assert_eq!(final_row["version"].as_i64(), Some(2));
        assert_eq!(final_row["journal_id"], "journal-year-post-0000003");
    })
    .await;
}

const PREPARE_REASON: &str = "Fiscal year closing preparation evidence";
const POST_REASON: &str = "Independent review posted the fiscal closing";
const FAIL_POST_KEY: &str = "year-post-5800001";
const USD_MINOR_FOR_THB_5000_AT_36: i64 = (5000 + 18) / 36;

async fn seed_with(pool: &Pool, expense_debit: i64, revenue_credit: i64) {
    let root =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../migrations/postgres");
    let files = load_migrations(root, MigrationTrack::HoldingWrite)
        .await
        .unwrap();
    migrate_database(pool, MigrationTrack::HoldingWrite, &files)
        .await
        .unwrap();
    let cash_net = revenue_credit - expense_debit;
    let cash_debit = cash_net.max(0);
    let cash_credit = (-cash_net).max(0);
    let mut conn = pool.raw().acquire().await.unwrap();
    let mut tx = conn.begin_with("BEGIN").await.unwrap();
    sqlx::raw_sql(
        "INSERT INTO organization_nodes(id,kind,slug,display_name,parent_id,company_id,branch_id,status,hierarchy_revision) VALUES \
         ('co','company','co','Acme Co',NULL,'co',NULL,'active',1); \
         INSERT INTO finance_charts(id,company_id,name,base_currency,accounting_basis,status,created_by,created_at,updated_at) VALUES \
         ('ch-1','co','Main','THB','accrual','active','maker-1',0,0); \
         INSERT INTO finance_accounts(id,chart_id,company_id,code,name,category,currency,control_kind,status,created_at,updated_at) VALUES \
         ('acc-cash','ch-1','co','100','Cash','asset','THB','none','active',0,0), \
         ('acc-capital','ch-1','co','300','Paid-in capital','equity','THB','none','active',0,0), \
         ('acc-revenue','ch-1','co','400','Sales revenue','revenue','THB','none','active',0,0), \
         ('acc-expense','ch-1','co','500','Administrative expenses','expense','THB','none','active',0,0); \
         INSERT INTO finance_accounting_profiles(id,company_id,statutory_chart_id,standard,fiscal_start_month,effective_date,eligibility_evidence,policy_evidence,tax_basis,inventory_policy,depreciation_policy,status,version,prepared_by,reviewed_by,created_at) VALUES \
         ('prof-1','co','ch-1','TFRS for NPAEs',1,'2025-01-01','eligible-evidence','policy-evidence','current_tax','moving_average','straight_line','approved',1,'profile-maker','profile-checker',0); \
         INSERT INTO finance_periods(id,company_id,name,start_date,end_date,created_at) VALUES \
         ('per-2025','co','2025','2025-01-01','2025-12-31',0), \
         ('per-2026','co','2026','2026-01-01','2026-12-31',0); \
         INSERT INTO finance_journals(id,company_id,chart_id,period_id,journal_number,entry_date,currency,fx_rate_micros,source_type,source_id,status,created_by,posted_by,posted_at,created_at,updated_at) VALUES \
         ('jrn-2025','co','ch-1','per-2025','J-2025-1','2025-06-01','THB',1000000,'manual',NULL,'posted','maker-1','maker-1',1,1,1), \
         ('jrn-2026','co','ch-1','per-2026','J-2026-1','2026-06-01','THB',1000000,'invoice','inv-2026-1','posted','maker-1','maker-1',1,1,1); \
         INSERT INTO finance_journal_lines(id,journal_id,account_id,debit_minor,credit_minor,base_debit_minor,base_credit_minor,ordinal) VALUES \
         ('ln-2025-1','jrn-2025','acc-cash',10000,0,10000,0,0), \
         ('ln-2025-2','jrn-2025','acc-capital',0,10000,0,10000,1)",
    )
    .execute(&mut *tx)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO finance_journal_lines(id,journal_id,account_id,debit_minor,credit_minor,base_debit_minor,base_credit_minor,ordinal) VALUES ('ln-2026-2','jrn-2026','acc-expense',$1,0,$2,0,1),('ln-2026-3','jrn-2026','acc-revenue',0,$3,0,$4,2)",
    )
    .bind(expense_debit)
    .bind(expense_debit)
    .bind(revenue_credit)
    .bind(revenue_credit)
    .execute(&mut *tx)
    .await
    .unwrap();
    if cash_net != 0 {
        sqlx::query(
            "INSERT INTO finance_journal_lines(id,journal_id,account_id,debit_minor,credit_minor,base_debit_minor,base_credit_minor,ordinal) VALUES ('ln-2026-1','jrn-2026','acc-cash',$1,$2,$3,$4,0)",
        )
        .bind(cash_debit)
        .bind(cash_credit)
        .bind(cash_debit)
        .bind(cash_credit)
        .execute(&mut *tx)
        .await
        .unwrap();
    }
    tx.commit().await.unwrap();
    let mut conn = pool.raw().acquire().await.unwrap();
    let revision: i64 =
        sqlx::query_scalar("SELECT revision FROM finance_reporting_revisions WHERE chart_id='ch-1'")
            .fetch_one(&mut *conn)
            .await
            .unwrap();
    assert_eq!(revision, if cash_net == 0 { 11 } else { 12 });
}

async fn seed_fx(pool: &Pool) {
    let mut conn = pool.raw().acquire().await.unwrap();
    sqlx::query(
        "INSERT INTO company_fx_rates(id,company_id,currency,effective_date,currency_per_usd,confirmed_by,confirmed_at,note) VALUES('fx-thb-1','co','THB','2026-01-01',36,'maker-1',1,'')",
    )
    .execute(&mut *conn)
    .await
    .unwrap();
}

async fn journal_lines(pool: &Pool, journal_id: &str) -> Vec<(String, i64, i64, i64, i64)> {
    let mut conn = pool.raw().acquire().await.unwrap();
    sqlx::query_as(
        "SELECT account_id,debit_minor,credit_minor,base_debit_minor,base_credit_minor FROM finance_journal_lines WHERE journal_id=$1 ORDER BY ordinal",
    )
    .bind(journal_id)
    .fetch_all(&mut *conn)
    .await
    .unwrap()
}

async fn ledger_counts(pool: &Pool, key: &str, closing_id: &str) -> (i64, i64, i64, i64) {
    let mut conn = pool.raw().acquire().await.unwrap();
    let receipts: i64 =
        sqlx::query_scalar("SELECT count(*) FROM command_receipts WHERE command_id=$1")
            .bind(key)
            .fetch_one(&mut *conn)
            .await
            .unwrap();
    let audit: i64 = sqlx::query_scalar("SELECT count(*) FROM audit_events WHERE command_id=$1")
        .bind(key)
        .fetch_one(&mut *conn)
        .await
        .unwrap();
    let outbox: i64 = sqlx::query_scalar("SELECT count(*) FROM outbox_events WHERE command_id=$1")
        .bind(key)
        .fetch_one(&mut *conn)
        .await
        .unwrap();
    let events: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM finance_year_closing_events WHERE closing_id=$1",
    )
    .bind(closing_id)
    .fetch_one(&mut *conn)
    .await
    .unwrap();
    (receipts, audit, outbox, events)
}

async fn money_snapshot_count(pool: &Pool, closing_id: &str) -> i64 {
    let mut conn = pool.raw().acquire().await.unwrap();
    sqlx::query_scalar(
        "SELECT count(*) FROM money_transaction_snapshots WHERE company_id='co' AND source_type='finance_year_closing' AND source_id=$1 AND amount_kind='profit_transfer'",
    )
    .bind(closing_id)
    .fetch_one(&mut *conn)
    .await
    .unwrap()
}

async fn money_snapshot_row(pool: &Pool, closing_id: &str) -> Value {
    let mut conn = pool.raw().acquire().await.unwrap();
    sqlx::query_scalar(
        "SELECT to_jsonb(m) FROM money_transaction_snapshots m WHERE company_id='co' AND source_type='finance_year_closing' AND source_id=$1 AND amount_kind='profit_transfer'",
    )
    .bind(closing_id)
    .fetch_one(&mut *conn)
    .await
    .unwrap()
}

async fn ledger_actor(pool: &Pool, key: &str) -> (String, String, String) {
    let mut conn = pool.raw().acquire().await.unwrap();
    let receipt_actor: String =
        sqlx::query_scalar("SELECT actor_id FROM command_receipts WHERE command_id=$1")
            .bind(key)
            .fetch_one(&mut *conn)
            .await
            .unwrap();
    let (audit_actor, audit_assignment): (String, String) = sqlx::query_as(
        "SELECT actor_id,assignment_id FROM audit_events WHERE command_id=$1",
    )
    .bind(key)
    .fetch_one(&mut *conn)
    .await
    .unwrap();
    (receipt_actor, audit_actor, audit_assignment)
}

async fn install_outbox_failure(pool: &Pool) {
    let mut conn = pool.raw().acquire().await.unwrap();
    sqlx::raw_sql(
        "CREATE OR REPLACE FUNCTION yrtest58_block_outbox() RETURNS trigger LANGUAGE plpgsql AS $$ BEGIN IF NEW.command_id='year-post-5800001' THEN RAISE EXCEPTION 'yrtest58 synthetic outbox failure' USING ERRCODE='23514'; END IF; RETURN NEW; END; $$",
    )
    .execute(&mut *conn)
    .await
    .unwrap();
    sqlx::raw_sql(
        "CREATE TRIGGER yrtest58_block_outbox_trigger BEFORE INSERT ON outbox_events FOR EACH ROW EXECUTE FUNCTION yrtest58_block_outbox()",
    )
    .execute(&mut *conn)
    .await
    .unwrap();
}

async fn drop_outbox_failure(pool: &Pool) {
    let mut conn = pool.raw().acquire().await.unwrap();
    sqlx::raw_sql("DROP TRIGGER yrtest58_block_outbox_trigger ON outbox_events")
        .execute(&mut *conn)
        .await
        .unwrap();
    sqlx::raw_sql("DROP FUNCTION yrtest58_block_outbox()")
        .execute(&mut *conn)
        .await
        .unwrap();
}

#[tokio::test]
async fn year_closing_post_outbox_failure_rolls_back_then_retry_postgres() {
    fixture::with_database(4, |pool| async move {
        seed_with(&pool, 2000, 7000).await;
        seed_fx(&pool).await;
        assert_eq!(USD_MINOR_FOR_THB_5000_AT_36, 139);
        let maker_actor = yc_actor("maker-1", "assign-maker");
        let checker_actor = yc_actor("checker-1", "assign-checker");
        let prepared = yc_prepare_once(
            &pool,
            &CommandKey::new("year-prepare-5801").unwrap(),
            &maker_actor,
            &yc_write_facts(),
            &yc_input(PREPARE_REASON),
        )
        .await
        .unwrap();
        assert_eq!(prepared.id, "year-closing-year-prepare-5801");
        assert_eq!(prepared.status, "draft");
        assert_eq!(prepared.version, 1);
        assert_eq!(prepared.profit_minor, 5000);
        let draft = closing_row(&pool, &prepared.id).await;
        assert_eq!(draft["status"], "draft");
        assert_eq!(draft["profit_minor"].as_i64(), Some(5000));
        assert!(draft["journal_id"].is_null());
        let snapshot: Value =
            serde_json::from_str(draft["snapshot_json"].as_str().unwrap()).unwrap();
        assert_eq!(snapshot["profitMinor"].as_i64(), Some(5000));
        assert_eq!(
            snapshot["sourceFingerprint"].as_str(),
            Some(prepared.source_fingerprint.as_str())
        );
        assert_eq!(snapshot["accounts"].as_array().unwrap().len(), 2);
        assert_eq!(fiscal_journal_count(&pool).await, 0);
        assert_eq!(money_snapshot_count(&pool, &prepared.id).await, 0);
        assert_eq!(
            ledger_counts(&pool, FAIL_POST_KEY, &prepared.id).await,
            (0, 0, 0, 1)
        );
        install_outbox_failure(&pool).await;
        let post_key = CommandKey::new(FAIL_POST_KEY).unwrap();
        let failed = yc_decide_once(
            &pool,
            &post_key,
            &checker_actor,
            &yc_approve_facts(),
            &prepared.id,
            "post",
            &yc_decision(1, POST_REASON),
        )
        .await;
        assert_eq!(
            error_code(failed.as_ref().err().unwrap()),
            "FINANCE_YEAR_CLOSING_COMMAND_UNAVAILABLE"
        );
        let after_failure = closing_row(&pool, &prepared.id).await;
        assert_eq!(after_failure["status"], "draft");
        assert_eq!(after_failure["version"].as_i64(), Some(1));
        assert!(after_failure["journal_id"].is_null());
        assert_eq!(fiscal_journal_count(&pool).await, 0);
        assert_eq!(money_snapshot_count(&pool, &prepared.id).await, 0);
        assert_eq!(
            ledger_counts(&pool, FAIL_POST_KEY, &prepared.id).await,
            (0, 0, 0, 1)
        );
        drop_outbox_failure(&pool).await;
        let posted = yc_decide_once(
            &pool,
            &post_key,
            &checker_actor,
            &yc_approve_facts(),
            &prepared.id,
            "post",
            &yc_decision(1, POST_REASON),
        )
        .await
        .unwrap();
        assert_eq!(posted.id, prepared.id);
        assert_eq!(posted.status, "posted");
        assert_eq!(posted.version, 2);
        assert_eq!(posted.profit_minor, 5000);
        assert_eq!(
            posted.journal_id.as_deref(),
            Some("journal-year-post-5800001")
        );
        assert_eq!(
            journal_lines(&pool, posted.journal_id.as_deref().unwrap()).await,
            vec![
                ("acc-revenue".to_owned(), 7000, 0, 7000, 0),
                ("acc-expense".to_owned(), 0, 2000, 0, 2000),
                ("acc-capital".to_owned(), 0, 5000, 0, 5000),
            ]
        );
        assert_eq!(fiscal_journal_count(&pool).await, 1);
        assert_eq!(money_snapshot_count(&pool, &prepared.id).await, 1);
        let money = money_snapshot_row(&pool, &prepared.id).await;
        assert_eq!(money["company_id"], "co");
        assert_eq!(money["source_type"], "finance_year_closing");
        assert_eq!(money["source_id"], prepared.id.as_str());
        assert_eq!(money["amount_kind"], "profit_transfer");
        assert_eq!(money["transaction_date"], "2026-12-31");
        assert_eq!(money["currency"], "THB");
        assert_eq!(money["currency_scale"].as_i64(), Some(2));
        assert_eq!(money["amount_units"].as_i64(), Some(5000));
        assert_eq!(
            money["usd_units"].as_i64(),
            Some(USD_MINOR_FOR_THB_5000_AT_36)
        );
        assert_eq!(money["fx_rate_id"], "fx-thb-1");
        assert_eq!(money["used_latest_fallback"], false);
        assert_eq!(money["captured_at"].as_i64(), Some(20));
        assert_eq!(
            ledger_counts(&pool, FAIL_POST_KEY, &prepared.id).await,
            (1, 1, 1, 2)
        );
        assert_eq!(
            ledger_actor(&pool, FAIL_POST_KEY).await,
            (
                "checker-1".to_owned(),
                "checker-1".to_owned(),
                "assign-checker".to_owned()
            )
        );
        let replayed = yc_decide_once(
            &pool,
            &post_key,
            &checker_actor,
            &yc_approve_facts(),
            &prepared.id,
            "post",
            &yc_decision(1, POST_REASON),
        )
        .await
        .unwrap();
        assert_eq!(replayed.id, posted.id);
        assert_eq!(replayed.status, posted.status);
        assert_eq!(replayed.version, posted.version);
        assert_eq!(replayed.profit_minor, posted.profit_minor);
        assert_eq!(replayed.journal_id, posted.journal_id);
        assert_eq!(fiscal_journal_count(&pool).await, 1);
        assert_eq!(money_snapshot_count(&pool, &prepared.id).await, 1);
        assert_eq!(
            ledger_counts(&pool, FAIL_POST_KEY, &prepared.id).await,
            (1, 1, 1, 2)
        );
    })
    .await;
}

#[tokio::test]
async fn year_closing_post_outbox_failure_disabled_facts_rolls_back_then_retry_postgres() {
    fixture::with_database(4, |pool| async move {
        seed_with(&pool, 2000, 7000).await;
        seed_fx(&pool).await;
        let maker_actor = yc_actor("maker-1", "assign-maker");
        let checker_actor = yc_actor("checker-1", "assign-checker");
        let prepared = yc_prepare_once(
            &pool,
            &CommandKey::new("year-prepare-5801").unwrap(),
            &maker_actor,
            &yc_write_facts_disabled(),
            &yc_input(PREPARE_REASON),
        )
        .await
        .unwrap();
        assert_eq!(prepared.status, "draft");
        assert_eq!(prepared.version, 1);
        assert_eq!(prepared.profit_minor, 5000);
        let before_failure = closing_row(&pool, &prepared.id).await;
        install_outbox_failure(&pool).await;
        let post_key = CommandKey::new(FAIL_POST_KEY).unwrap();
        let failed = yc_decide_once(
            &pool,
            &post_key,
            &checker_actor,
            &yc_approve_facts_disabled(),
            &prepared.id,
            "post",
            &yc_decision(1, POST_REASON),
        )
        .await;
        assert_eq!(
            error_code(failed.as_ref().err().unwrap()),
            "FINANCE_YEAR_CLOSING_COMMAND_UNAVAILABLE"
        );
        assert_eq!(closing_row(&pool, &prepared.id).await, before_failure);
        assert_eq!(fiscal_journal_count(&pool).await, 0);
        assert_eq!(money_snapshot_count(&pool, &prepared.id).await, 0);
        assert_eq!(
            ledger_counts(&pool, FAIL_POST_KEY, &prepared.id).await,
            (0, 0, 0, 1)
        );
        drop_outbox_failure(&pool).await;
        let posted = yc_decide_once(
            &pool,
            &post_key,
            &checker_actor,
            &yc_approve_facts_disabled(),
            &prepared.id,
            "post",
            &yc_decision(1, POST_REASON),
        )
        .await
        .unwrap();
        assert_eq!(posted.status, "posted");
        assert_eq!(posted.version, 2);
        assert_eq!(posted.profit_minor, 5000);
        assert_eq!(fiscal_journal_count(&pool).await, 1);
        assert_eq!(money_snapshot_count(&pool, &prepared.id).await, 1);
        assert_eq!(
            ledger_counts(&pool, FAIL_POST_KEY, &prepared.id).await,
            (1, 1, 1, 2)
        );
        let replayed = yc_decide_once(
            &pool,
            &post_key,
            &checker_actor,
            &yc_approve_facts_disabled(),
            &prepared.id,
            "post",
            &yc_decision(1, POST_REASON),
        )
        .await
        .unwrap();
        assert_eq!(replayed.id, posted.id);
        assert_eq!(replayed.status, posted.status);
        assert_eq!(replayed.version, posted.version);
        assert_eq!(replayed.profit_minor, posted.profit_minor);
        assert_eq!(replayed.journal_id, posted.journal_id);
        assert_eq!(fiscal_journal_count(&pool).await, 1);
        assert_eq!(money_snapshot_count(&pool, &prepared.id).await, 1);
    })
    .await;
}

#[tokio::test]
async fn year_closing_signed_loss_debits_retained_earnings_postgres() {
    fixture::with_database(4, |pool| async move {
        seed_with(&pool, 7000, 2000).await;
        seed_fx(&pool).await;
        let maker_actor = yc_actor("maker-1", "assign-maker");
        let checker_actor = yc_actor("checker-1", "assign-checker");
        let prepared = yc_prepare_once(
            &pool,
            &CommandKey::new("year-prepare-5802").unwrap(),
            &maker_actor,
            &yc_write_facts(),
            &yc_input(PREPARE_REASON),
        )
        .await
        .unwrap();
        assert_eq!(prepared.profit_minor, -5000);
        let draft = closing_row(&pool, &prepared.id).await;
        let snapshot: Value =
            serde_json::from_str(draft["snapshot_json"].as_str().unwrap()).unwrap();
        assert_eq!(snapshot["profitMinor"].as_i64(), Some(-5000));
        let posted = yc_decide_once(
            &pool,
            &CommandKey::new("year-post-5800002").unwrap(),
            &checker_actor,
            &yc_approve_facts(),
            &prepared.id,
            "post",
            &yc_decision(1, POST_REASON),
        )
        .await
        .unwrap();
        assert_eq!(posted.status, "posted");
        assert_eq!(posted.profit_minor, -5000);
        assert_eq!(
            journal_lines(&pool, posted.journal_id.as_deref().unwrap()).await,
            vec![
                ("acc-revenue".to_owned(), 2000, 0, 2000, 0),
                ("acc-expense".to_owned(), 0, 7000, 0, 7000),
                ("acc-capital".to_owned(), 5000, 0, 5000, 0),
            ]
        );
        assert_eq!(fiscal_journal_count(&pool).await, 1);
        assert_eq!(money_snapshot_count(&pool, &prepared.id).await, 1);
        let money = money_snapshot_row(&pool, &prepared.id).await;
        assert_eq!(money["company_id"], "co");
        assert_eq!(money["source_type"], "finance_year_closing");
        assert_eq!(money["source_id"], prepared.id.as_str());
        assert_eq!(money["amount_kind"], "profit_transfer");
        assert_eq!(money["transaction_date"], "2026-12-31");
        assert_eq!(money["currency"], "THB");
        assert_eq!(money["currency_scale"].as_i64(), Some(2));
        assert_eq!(money["amount_units"].as_i64(), Some(-5000));
        assert_eq!(
            money["usd_units"].as_i64(),
            Some(-USD_MINOR_FOR_THB_5000_AT_36)
        );
        assert_eq!(money["fx_rate_id"], "fx-thb-1");
        assert_eq!(money["used_latest_fallback"], false);
        assert_eq!(money["captured_at"].as_i64(), Some(20));
    })
    .await;
}

#[tokio::test]
async fn year_closing_zero_profit_writes_no_retained_line_postgres() {
    fixture::with_database(4, |pool| async move {
        seed_with(&pool, 5000, 5000).await;
        seed_fx(&pool).await;
        let maker_actor = yc_actor("maker-1", "assign-maker");
        let checker_actor = yc_actor("checker-1", "assign-checker");
        let prepared = yc_prepare_once(
            &pool,
            &CommandKey::new("year-prepare-5803").unwrap(),
            &maker_actor,
            &yc_write_facts(),
            &yc_input(PREPARE_REASON),
        )
        .await
        .unwrap();
        assert_eq!(prepared.profit_minor, 0);
        let posted = yc_decide_once(
            &pool,
            &CommandKey::new("year-post-5800003").unwrap(),
            &checker_actor,
            &yc_approve_facts(),
            &prepared.id,
            "post",
            &yc_decision(1, POST_REASON),
        )
        .await
        .unwrap();
        assert_eq!(posted.status, "posted");
        assert_eq!(posted.profit_minor, 0);
        assert_eq!(
            journal_lines(&pool, posted.journal_id.as_deref().unwrap()).await,
            vec![
                ("acc-revenue".to_owned(), 5000, 0, 5000, 0),
                ("acc-expense".to_owned(), 0, 5000, 0, 5000),
            ]
        );
        assert_eq!(fiscal_journal_count(&pool).await, 1);
        assert_eq!(money_snapshot_count(&pool, &prepared.id).await, 1);
        let money = money_snapshot_row(&pool, &prepared.id).await;
        assert_eq!(money["company_id"], "co");
        assert_eq!(money["source_type"], "finance_year_closing");
        assert_eq!(money["source_id"], prepared.id.as_str());
        assert_eq!(money["amount_kind"], "profit_transfer");
        assert_eq!(money["transaction_date"], "2026-12-31");
        assert_eq!(money["currency"], "THB");
        assert_eq!(money["currency_scale"].as_i64(), Some(2));
        assert_eq!(money["amount_units"].as_i64(), Some(0));
        assert_eq!(money["usd_units"].as_i64(), Some(0));
        assert_eq!(money["fx_rate_id"], "fx-thb-1");
        assert_eq!(money["used_latest_fallback"], false);
        assert_eq!(money["captured_at"].as_i64(), Some(20));
    })
    .await;
}

#[tokio::test]
async fn year_closing_reject_creates_no_journal_postgres() {
    fixture::with_database(4, |pool| async move {
        seed_with(&pool, 2000, 7000).await;
        seed_fx(&pool).await;
        let maker_actor = yc_actor("maker-1", "assign-maker");
        let checker_actor = yc_actor("checker-1", "assign-checker");
        let prepared = yc_prepare_once(
            &pool,
            &CommandKey::new("year-prepare-5804").unwrap(),
            &maker_actor,
            &yc_write_facts(),
            &yc_input(PREPARE_REASON),
        )
        .await
        .unwrap();
        assert_eq!(prepared.profit_minor, 5000);
        let rejected = yc_decide_once(
            &pool,
            &CommandKey::new("year-post-5800004").unwrap(),
            &checker_actor,
            &yc_approve_facts(),
            &prepared.id,
            "reject",
            &yc_decision(1, "Independent review rejected this draft"),
        )
        .await
        .unwrap();
        assert_eq!(rejected.status, "rejected");
        assert_eq!(rejected.version, 2);
        assert_eq!(rejected.profit_minor, 5000);
        assert!(rejected.journal_id.is_none());
        let row = closing_row(&pool, &prepared.id).await;
        assert_eq!(row["status"], "rejected");
        assert!(row["journal_id"].is_null());
        assert_eq!(fiscal_journal_count(&pool).await, 0);
        assert_eq!(money_snapshot_count(&pool, &prepared.id).await, 0);
    })
    .await;
}

const RATE_POST_KEY: &str = "year-post-rate08";
const PRE_POST_KEY: &str = "year-post-pre08";

fn error_message(error: &Error) -> &'static str {
    match error {
        PgTransactionError::Business(error) => error.message,
        PgTransactionError::Persistence(_) => "PERSISTENCE",
    }
}

async fn seed_preexisting_snapshot(pool: &Pool, closing_id: &str) {
    let mut conn = pool.raw().acquire().await.unwrap();
    sqlx::query(
        "INSERT INTO money_transaction_snapshots(company_id,source_type,source_id,amount_kind,transaction_date,currency,currency_scale,amount_units,usd_units,fx_rate_id,used_latest_fallback,captured_at) VALUES('co','finance_year_closing',$1,'profit_transfer','2026-12-31','THB',2,5000,1,'fx-thb-1',false,99)",
    )
    .bind(closing_id)
    .execute(&mut *conn)
    .await
    .unwrap();
}

#[tokio::test]
async fn year_closing_missing_manual_rate_preserves_currency_and_writes_nothing_postgres() {
    fixture::with_database(4, |pool| async move {
        seed_with(&pool, 2000, 7000).await;
        let mut conn = pool.raw().acquire().await.unwrap();
        let fx_count: i64 =
            sqlx::query_scalar("SELECT count(*) FROM company_fx_rates WHERE company_id='co'")
                .fetch_one(&mut *conn)
                .await
                .unwrap();
        assert_eq!(fx_count, 0);
        let maker_actor = yc_actor("maker-1", "assign-maker");
        let checker_actor = yc_actor("checker-1", "assign-checker");
        let prepared = yc_prepare_once(
            &pool,
            &CommandKey::new("year-prepare-rate08").unwrap(),
            &maker_actor,
            &yc_write_facts(),
            &yc_input(PREPARE_REASON),
        )
        .await
        .unwrap();
        assert_eq!(prepared.id, "year-closing-year-prepare-rate08");
        assert_eq!(prepared.status, "draft");
        assert_eq!(prepared.version, 1);
        assert_eq!(prepared.profit_minor, 5000);
        let draft = closing_row(&pool, &prepared.id).await;
        assert_eq!(draft["status"], "draft");
        assert_eq!(draft["version"].as_i64(), Some(1));
        assert!(draft["journal_id"].is_null());
        assert_eq!(fiscal_journal_count(&pool).await, 0);
        assert_eq!(money_snapshot_count(&pool, &prepared.id).await, 0);
        assert_eq!(
            ledger_counts(&pool, RATE_POST_KEY, &prepared.id).await,
            (0, 0, 0, 1)
        );
        let failed = yc_decide_once(
            &pool,
            &CommandKey::new(RATE_POST_KEY).unwrap(),
            &checker_actor,
            &yc_approve_facts(),
            &prepared.id,
            "post",
            &yc_decision(1, POST_REASON),
        )
        .await;
        assert_eq!(
            error_code(failed.as_ref().err().unwrap()),
            "MANUAL_RATE_REQUIRED"
        );
        assert_eq!(
            error_message(failed.as_ref().err().unwrap()),
            "A confirmed manual THB/USD rate is required."
        );
        let after_failure = closing_row(&pool, &prepared.id).await;
        assert_eq!(after_failure, draft);
        assert_eq!(after_failure["status"], "draft");
        assert_eq!(after_failure["version"].as_i64(), Some(1));
        assert!(after_failure["journal_id"].is_null());
        assert_eq!(fiscal_journal_count(&pool).await, 0);
        assert_eq!(money_snapshot_count(&pool, &prepared.id).await, 0);
        assert_eq!(
            ledger_counts(&pool, RATE_POST_KEY, &prepared.id).await,
            (0, 0, 0, 1)
        );
    })
    .await;
}

#[tokio::test]
async fn year_closing_preexisting_money_snapshot_refuses_postgres() {
    fixture::with_database(4, |pool| async move {
        seed_with(&pool, 2000, 7000).await;
        seed_fx(&pool).await;
        let maker_actor = yc_actor("maker-1", "assign-maker");
        let checker_actor = yc_actor("checker-1", "assign-checker");
        let prepared = yc_prepare_once(
            &pool,
            &CommandKey::new("year-prepare-pre08").unwrap(),
            &maker_actor,
            &yc_write_facts(),
            &yc_input(PREPARE_REASON),
        )
        .await
        .unwrap();
        assert_eq!(prepared.id, "year-closing-year-prepare-pre08");
        assert_eq!(prepared.status, "draft");
        assert_eq!(prepared.version, 1);
        assert_eq!(prepared.profit_minor, 5000);
        let draft = closing_row(&pool, &prepared.id).await;
        assert_eq!(draft["status"], "draft");
        assert!(draft["journal_id"].is_null());
        assert_eq!(fiscal_journal_count(&pool).await, 0);
        assert_eq!(money_snapshot_count(&pool, &prepared.id).await, 0);
        seed_preexisting_snapshot(&pool, &prepared.id).await;
        assert_eq!(money_snapshot_count(&pool, &prepared.id).await, 1);
        let money_before = money_snapshot_row(&pool, &prepared.id).await;
        assert_eq!(money_before["company_id"], "co");
        assert_eq!(money_before["source_type"], "finance_year_closing");
        assert_eq!(money_before["source_id"], prepared.id.as_str());
        assert_eq!(money_before["amount_kind"], "profit_transfer");
        assert_eq!(money_before["transaction_date"], "2026-12-31");
        assert_eq!(money_before["currency"], "THB");
        assert_eq!(money_before["currency_scale"].as_i64(), Some(2));
        assert_eq!(money_before["amount_units"].as_i64(), Some(5000));
        assert_eq!(money_before["usd_units"].as_i64(), Some(1));
        assert_eq!(money_before["fx_rate_id"], "fx-thb-1");
        assert_eq!(money_before["used_latest_fallback"], false);
        assert_eq!(money_before["captured_at"].as_i64(), Some(99));
        let failed = yc_decide_once(
            &pool,
            &CommandKey::new(PRE_POST_KEY).unwrap(),
            &checker_actor,
            &yc_approve_facts(),
            &prepared.id,
            "post",
            &yc_decision(1, POST_REASON),
        )
        .await;
        assert_eq!(
            error_code(failed.as_ref().err().unwrap()),
            "MONEY_SNAPSHOT_CHANGED"
        );
        assert_eq!(
            error_message(failed.as_ref().err().unwrap()),
            "The Money source changed."
        );
        let after_failure = closing_row(&pool, &prepared.id).await;
        assert_eq!(after_failure, draft);
        assert_eq!(after_failure["status"], "draft");
        assert_eq!(after_failure["version"].as_i64(), Some(1));
        assert!(after_failure["journal_id"].is_null());
        assert_eq!(fiscal_journal_count(&pool).await, 0);
        assert_eq!(money_snapshot_count(&pool, &prepared.id).await, 1);
        assert_eq!(
            money_snapshot_row(&pool, &prepared.id).await,
            money_before
        );
        assert_eq!(
            ledger_counts(&pool, PRE_POST_KEY, &prepared.id).await,
            (0, 0, 0, 1)
        );
    })
    .await;
}

const DEFERRED_POST_KEY: &str = "year-post-trigger22";

async fn fx_thb_count(pool: &Pool) -> i64 {
    let mut conn = pool.raw().acquire().await.unwrap();
    sqlx::query_scalar(
        "SELECT count(*) FROM company_fx_rates WHERE company_id='co' AND currency='THB'",
    )
    .fetch_one(&mut *conn)
    .await
    .unwrap()
}

async fn deferred_quote_count(pool: &Pool) -> i64 {
    let mut conn = pool.raw().acquire().await.unwrap();
    sqlx::query_scalar("SELECT count(*) FROM company_fx_rates WHERE id='fx-thb-deferred22'")
        .fetch_one(&mut *conn)
        .await
        .unwrap()
}

async fn install_deferred_quote_trigger(pool: &Pool) {
    let mut conn = pool.raw().acquire().await.unwrap();
    sqlx::raw_sql(
        "CREATE OR REPLACE FUNCTION yrtrigger22_insert_deferred_quote() RETURNS trigger LANGUAGE plpgsql AS $$ BEGIN INSERT INTO company_fx_rates(id,company_id,currency,effective_date,currency_per_usd,confirmed_by,confirmed_at,note) VALUES('fx-thb-deferred22','co','THB','2026-12-01',35,'maker-1',2,'') ON CONFLICT (id) DO NOTHING; RETURN NULL; END; $$",
    )
    .execute(&mut *conn)
    .await
    .unwrap();
    sqlx::raw_sql(
        "CREATE CONSTRAINT TRIGGER yrtrigger22_deferred_quote_trigger AFTER INSERT ON outbox_events DEFERRABLE INITIALLY DEFERRED FOR EACH ROW WHEN (NEW.command_id = 'year-post-trigger22') EXECUTE FUNCTION yrtrigger22_insert_deferred_quote()",
    )
    .execute(&mut *conn)
    .await
    .unwrap();
}

async fn drop_deferred_quote_trigger(pool: &Pool) {
    let mut conn = pool.raw().acquire().await.unwrap();
    sqlx::raw_sql("DROP TRIGGER yrtrigger22_deferred_quote_trigger ON outbox_events")
        .execute(&mut *conn)
        .await
        .unwrap();
    sqlx::raw_sql("DROP FUNCTION yrtrigger22_insert_deferred_quote()")
        .execute(&mut *conn)
        .await
        .unwrap();
}

#[tokio::test]
async fn year_closing_deferred_better_quote_rolls_back_postgres() {
    fixture::with_database(4, |pool| async move {
        seed_with(&pool, 2000, 7000).await;
        seed_fx(&pool).await;
        assert_eq!(fx_thb_count(&pool).await, 1);
        assert_eq!(deferred_quote_count(&pool).await, 0);
        let maker_actor = yc_actor("maker-1", "assign-maker");
        let checker_actor = yc_actor("checker-1", "assign-checker");
        let prepared = yc_prepare_once(
            &pool,
            &CommandKey::new("year-prepare-trigger22").unwrap(),
            &maker_actor,
            &yc_write_facts(),
            &yc_input(PREPARE_REASON),
        )
        .await
        .unwrap();
        assert_eq!(prepared.id, "year-closing-year-prepare-trigger22");
        assert_eq!(prepared.status, "draft");
        assert_eq!(prepared.version, 1);
        assert_eq!(prepared.profit_minor, 5000);
        let draft = closing_row(&pool, &prepared.id).await;
        assert_eq!(draft["status"], "draft");
        assert_eq!(draft["version"].as_i64(), Some(1));
        assert!(draft["journal_id"].is_null());
        assert_eq!(fiscal_journal_count(&pool).await, 0);
        assert_eq!(money_snapshot_count(&pool, &prepared.id).await, 0);
        assert_eq!(
            ledger_counts(&pool, DEFERRED_POST_KEY, &prepared.id).await,
            (0, 0, 0, 1)
        );
        install_deferred_quote_trigger(&pool).await;
        let post_key = CommandKey::new(DEFERRED_POST_KEY).unwrap();
        let failed = yc_decide_once(
            &pool,
            &post_key,
            &checker_actor,
            &yc_approve_facts(),
            &prepared.id,
            "post",
            &yc_decision(1, POST_REASON),
        )
        .await;
        assert_eq!(
            error_code(failed.as_ref().err().unwrap()),
            "MONEY_SNAPSHOT_CHANGED"
        );
        assert_eq!(
            error_message(failed.as_ref().err().unwrap()),
            "The Money source changed."
        );
        let after_failure = closing_row(&pool, &prepared.id).await;
        assert_eq!(after_failure, draft);
        assert_eq!(after_failure["status"], "draft");
        assert_eq!(after_failure["version"].as_i64(), Some(1));
        assert!(after_failure["journal_id"].is_null());
        assert_eq!(fiscal_journal_count(&pool).await, 0);
        assert_eq!(money_snapshot_count(&pool, &prepared.id).await, 0);
        assert_eq!(
            ledger_counts(&pool, DEFERRED_POST_KEY, &prepared.id).await,
            (0, 0, 0, 1)
        );
        assert_eq!(fx_thb_count(&pool).await, 1);
        assert_eq!(deferred_quote_count(&pool).await, 0);
        drop_deferred_quote_trigger(&pool).await;
        assert_eq!(fx_thb_count(&pool).await, 1);
        assert_eq!(deferred_quote_count(&pool).await, 0);
        let posted = yc_decide_once(
            &pool,
            &post_key,
            &checker_actor,
            &yc_approve_facts(),
            &prepared.id,
            "post",
            &yc_decision(1, POST_REASON),
        )
        .await
        .unwrap();
        assert_eq!(posted.id, prepared.id);
        assert_eq!(posted.status, "posted");
        assert_eq!(posted.version, 2);
        assert_eq!(posted.profit_minor, 5000);
        assert_eq!(
            posted.journal_id.as_deref(),
            Some("journal-year-post-trigger22")
        );
        assert_eq!(
            journal_lines(&pool, posted.journal_id.as_deref().unwrap()).await,
            vec![
                ("acc-revenue".to_owned(), 7000, 0, 7000, 0),
                ("acc-expense".to_owned(), 0, 2000, 0, 2000),
                ("acc-capital".to_owned(), 0, 5000, 0, 5000),
            ]
        );
        assert_eq!(fiscal_journal_count(&pool).await, 1);
        assert_eq!(money_snapshot_count(&pool, &prepared.id).await, 1);
        let money = money_snapshot_row(&pool, &prepared.id).await;
        assert_eq!(money["company_id"], "co");
        assert_eq!(money["source_type"], "finance_year_closing");
        assert_eq!(money["source_id"], prepared.id.as_str());
        assert_eq!(money["amount_kind"], "profit_transfer");
        assert_eq!(money["transaction_date"], "2026-12-31");
        assert_eq!(money["currency"], "THB");
        assert_eq!(money["currency_scale"].as_i64(), Some(2));
        assert_eq!(money["amount_units"].as_i64(), Some(5000));
        assert_eq!(
            money["usd_units"].as_i64(),
            Some(USD_MINOR_FOR_THB_5000_AT_36)
        );
        assert_eq!(money["fx_rate_id"], "fx-thb-1");
        assert_eq!(money["used_latest_fallback"], false);
        assert_eq!(money["captured_at"].as_i64(), Some(20));
        assert_eq!(
            ledger_counts(&pool, DEFERRED_POST_KEY, &prepared.id).await,
            (1, 1, 1, 2)
        );
        assert_eq!(
            ledger_actor(&pool, DEFERRED_POST_KEY).await,
            (
                "checker-1".to_owned(),
                "checker-1".to_owned(),
                "assign-checker".to_owned()
            )
        );
        let replayed = yc_decide_once(
            &pool,
            &post_key,
            &checker_actor,
            &yc_approve_facts(),
            &prepared.id,
            "post",
            &yc_decision(1, POST_REASON),
        )
        .await
        .unwrap();
        assert_eq!(replayed.id, posted.id);
        assert_eq!(replayed.status, posted.status);
        assert_eq!(replayed.version, posted.version);
        assert_eq!(replayed.profit_minor, posted.profit_minor);
        assert_eq!(replayed.journal_id, posted.journal_id);
        assert_eq!(fiscal_journal_count(&pool).await, 1);
        assert_eq!(money_snapshot_count(&pool, &prepared.id).await, 1);
        assert_eq!(
            ledger_counts(&pool, DEFERRED_POST_KEY, &prepared.id).await,
            (1, 1, 1, 2)
        );
    })
    .await;
}

async fn yc_suppressed_counts(pool: &Pool, key: &str) -> (i64, i64, i64, i64) {
    let mut conn = pool.raw().acquire().await.unwrap();
    let receipts: i64 =
        sqlx::query_scalar("SELECT count(*) FROM command_receipts WHERE command_id=$1")
            .bind(key)
            .fetch_one(&mut *conn)
            .await
            .unwrap();
    let audit: i64 =
        sqlx::query_scalar("SELECT count(*) FROM audit_events WHERE command_id=$1")
            .bind(key)
            .fetch_one(&mut *conn)
            .await
            .unwrap();
    let outbox: i64 =
        sqlx::query_scalar("SELECT count(*) FROM outbox_events WHERE command_id=$1")
            .bind(key)
            .fetch_one(&mut *conn)
            .await
            .unwrap();
    let events: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM finance_year_closing_events WHERE command_id=$1",
    )
    .bind(key)
    .fetch_one(&mut *conn)
    .await
    .unwrap();
    (receipts, audit, outbox, events)
}

async fn yc_suppressed_trigger_count(pool: &Pool) -> i64 {
    let mut conn = pool.raw().acquire().await.unwrap();
    sqlx::query_scalar(
        "SELECT count(*) FROM pg_trigger t JOIN pg_inherits i ON i.inhrelid = t.tgrelid JOIN pg_class p ON p.oid = i.inhparent WHERE p.relname = 'command_receipts' AND t.tgname = 'yrzero22_suppress_receipt_trigger' AND NOT t.tgisinternal",
    )
    .fetch_one(&mut *conn)
    .await
    .unwrap()
}

async fn yc_install_suppressed_receipt(pool: &Pool) {
    let partitions = yc_receipt_partitions(pool).await;
    let mut conn = pool.raw().acquire().await.unwrap();
    sqlx::raw_sql(
        "CREATE OR REPLACE FUNCTION yrzero22_suppress_receipt() RETURNS trigger LANGUAGE plpgsql AS $$ BEGIN RETURN NULL; END; $$",
    )
    .execute(&mut *conn)
    .await
    .unwrap();
    sqlx::raw_sql(
        "DO $$ DECLARE r record; BEGIN FOR r IN SELECT inhrelid::regclass::text AS relation FROM pg_inherits WHERE inhparent = 'command_receipts'::regclass LOOP EXECUTE format('DROP TRIGGER IF EXISTS yrzero22_suppress_receipt_trigger ON %s', r.relation); END LOOP; END $$",
    )
    .execute(&mut *conn)
    .await
    .unwrap();
    sqlx::raw_sql(
        "DO $$ DECLARE r record; BEGIN FOR r IN SELECT inhrelid::regclass::text AS relation FROM pg_inherits WHERE inhparent = 'command_receipts'::regclass LOOP EXECUTE format('CREATE TRIGGER yrzero22_suppress_receipt_trigger BEFORE INSERT ON %s FOR EACH ROW EXECUTE FUNCTION yrzero22_suppress_receipt()', r.relation); END LOOP; END $$",
    )
    .execute(&mut *conn)
    .await
    .unwrap();
    drop(conn);
    assert_eq!(
        yc_suppressed_trigger_count(pool).await,
        partitions.len() as i64
    );
}

async fn yc_drop_suppressed_receipt(pool: &Pool) {
    let partitions = yc_receipt_partitions(pool).await;
    assert_eq!(
        yc_suppressed_trigger_count(pool).await,
        partitions.len() as i64
    );
    let mut conn = pool.raw().acquire().await.unwrap();
    sqlx::raw_sql(
        "DO $$ DECLARE r record; BEGIN FOR r IN SELECT inhrelid::regclass::text AS relation FROM pg_inherits WHERE inhparent = 'command_receipts'::regclass LOOP EXECUTE format('DROP TRIGGER yrzero22_suppress_receipt_trigger ON %s', r.relation); END LOOP; END $$",
    )
    .execute(&mut *conn)
    .await
    .unwrap();
    drop(conn);
    assert_eq!(yc_suppressed_trigger_count(pool).await, 0);
    let mut conn = pool.raw().acquire().await.unwrap();
    sqlx::raw_sql("DROP FUNCTION yrzero22_suppress_receipt()")
        .execute(&mut *conn)
        .await
        .unwrap();
}

async fn yc_receipt_probe(pool: &Pool, key: &str, record_id: &str) -> u64 {
    let mut conn = pool.raw().acquire().await.unwrap();
    let result = sqlx::query(
        "INSERT INTO command_receipts(command_id,operation,actor_id,request_hash,record_id,result_json,created_at,authority_json) VALUES($1,$2,$3,$4,$5,$6,$7,$8) ON CONFLICT(command_id) DO NOTHING",
    )
    .bind(key)
    .bind("finance.year-close.post")
    .bind("checker-1")
    .bind(sha256_hex(key))
    .bind(record_id)
    .bind("{}")
    .bind(20_i64)
    .bind("{\"role\":\"finance_maker\",\"assignmentId\":\"assign-checker\",\"companyId\":\"co\",\"branchId\":null,\"departmentId\":null}")
    .execute(&mut *conn)
    .await
    .unwrap();
    result.rows_affected()
}

#[tokio::test]
async fn year_closing_post_suppressed_receipt_rolls_back_then_retry_postgres() {
    fixture::with_database(4, |pool| async move {
        seed(&pool).await;
        let mut conn = pool.raw().acquire().await.unwrap();
        sqlx::query(
            "INSERT INTO company_fx_rates(id,company_id,currency,effective_date,currency_per_usd,confirmed_by,confirmed_at,note) VALUES('fx-thb-1','co','THB','2026-01-01',36,'maker-1',1,'')",
        )
        .execute(&mut *conn)
        .await
        .unwrap();
        drop(conn);
        let maker_actor = yc_actor("maker-1", "assign-maker");
        let checker_actor = yc_actor("checker-1", "assign-checker");
        let prepared = yc_prepare_once(
            &pool,
            &CommandKey::new("year-prepare-2201").unwrap(),
            &maker_actor,
            &yc_write_facts(),
            &yc_input("Fiscal year closing preparation evidence"),
        )
        .await
        .unwrap();
        assert_eq!(prepared.id, "year-closing-year-prepare-2201");
        assert_eq!(prepared.status, "draft");
        assert_eq!(prepared.version, 1);
        assert_eq!(prepared.profit_minor, 5000);
        let draft = closing_row(&pool, &prepared.id).await;
        assert_eq!(draft["status"], "draft");
        assert!(draft["journal_id"].is_null());
        assert_eq!(fiscal_journal_count(&pool).await, 0);
        let post_key = CommandKey::new("year-post-2200001").unwrap();
        assert_eq!(
            yc_suppressed_counts(&pool, post_key.as_str()).await,
            (0, 0, 0, 0)
        );
        yc_install_suppressed_receipt(&pool).await;
        let witness_key = CommandKey::new("year-post-2200001-witness").unwrap();
        assert_eq!(
            yc_receipt_probe(&pool, witness_key.as_str(), &prepared.id).await,
            0
        );
        assert_eq!(
            yc_suppressed_counts(&pool, witness_key.as_str()).await,
            (0, 0, 0, 0)
        );
        let failed = yc_decide_once(
            &pool,
            &post_key,
            &checker_actor,
            &yc_approve_facts(),
            &prepared.id,
            "post",
            &yc_decision(1, "Independent review posted the fiscal closing"),
        )
        .await;
        assert_eq!(
            yc_receipt_probe(&pool, witness_key.as_str(), &prepared.id).await,
            0
        );
        yc_drop_suppressed_receipt(&pool).await;
        assert_eq!(
            yc_receipt_probe(&pool, witness_key.as_str(), &prepared.id).await,
            1
        );
        let mut conn = pool.raw().acquire().await.unwrap();
        sqlx::query("DELETE FROM command_receipts WHERE command_id=$1")
            .bind(witness_key.as_str())
            .execute(&mut *conn)
            .await
            .unwrap();
        drop(conn);
        let failed_error = failed.as_ref().err().unwrap();
        assert_eq!(
            error_code(failed_error),
            "FINANCE_YEAR_CLOSING_COMMAND_UNAVAILABLE"
        );
        assert_eq!(
            error_message(failed_error),
            "The year closing command is unavailable."
        );
        match failed_error {
            PgTransactionError::Business(error) => {
                assert_eq!(error.kind, FailureKind::Unavailable);
                assert_eq!(error.code, "FINANCE_YEAR_CLOSING_COMMAND_UNAVAILABLE");
            }
            PgTransactionError::Persistence(_) => {
                panic!("suppressed receipt failure must be business UNAVAILABLE")
            }
        }
        let after_failure = closing_row(&pool, &prepared.id).await;
        assert_eq!(after_failure, draft);
        assert_eq!(after_failure["status"], "draft");
        assert_eq!(after_failure["version"].as_i64(), Some(1));
        assert!(after_failure["journal_id"].is_null());
        assert_eq!(fiscal_journal_count(&pool).await, 0);
        assert_eq!(money_snapshot_count(&pool, &prepared.id).await, 0);
        assert_eq!(
            yc_suppressed_counts(&pool, post_key.as_str()).await,
            (0, 0, 0, 0)
        );
        let posted = yc_decide_once(
            &pool,
            &post_key,
            &checker_actor,
            &yc_approve_facts(),
            &prepared.id,
            "post",
            &yc_decision(1, "Independent review posted the fiscal closing"),
        )
        .await
        .unwrap();
        assert_eq!(posted.id, prepared.id);
        assert_eq!(posted.status, "posted");
        assert_eq!(posted.version, 2);
        assert_eq!(posted.profit_minor, 5000);
        assert_eq!(
            posted.journal_id.as_deref(),
            Some("journal-year-post-2200001")
        );
        let row = closing_row(&pool, &prepared.id).await;
        assert_eq!(row["status"], "posted");
        assert_eq!(row["version"].as_i64(), Some(2));
        assert_eq!(row["reviewed_by"], "checker-1");
        assert_eq!(row["journal_id"], "journal-year-post-2200001");
        assert_eq!(fiscal_journal_count(&pool).await, 1);
        assert_eq!(
            yc_suppressed_counts(&pool, post_key.as_str()).await,
            (1, 1, 1, 1)
        );
        let mut conn = pool.raw().acquire().await.unwrap();
        let lines: Vec<(String, i64, i64)> = sqlx::query_as(
            "SELECT account_id,debit_minor,credit_minor FROM finance_journal_lines WHERE journal_id=$1 ORDER BY ordinal",
        )
        .bind(posted.journal_id.as_deref().unwrap())
        .fetch_all(&mut *conn)
        .await
        .unwrap();
        assert_eq!(
            lines,
            vec![
                ("acc-revenue".to_owned(), 7000, 0),
                ("acc-expense".to_owned(), 0, 2000),
                ("acc-capital".to_owned(), 0, 5000),
            ]
        );
    })
    .await;
}

async fn yc_receipt_partitions(pool: &Pool) -> Vec<String> {
    let partitions: Vec<String> = {
        let mut conn = pool.raw().acquire().await.unwrap();
        sqlx::query_scalar(
            "SELECT c.relname::text FROM pg_inherits i JOIN pg_class c ON c.oid = i.inhrelid JOIN pg_class p ON p.oid = i.inhparent WHERE p.relname = 'command_receipts' ORDER BY c.relname",
        )
        .fetch_all(&mut *conn)
        .await
        .unwrap()
    };
    assert!(!partitions.is_empty());
    partitions
}

async fn yc_mismatch_trigger_count(pool: &Pool) -> i64 {
    let mut conn = pool.raw().acquire().await.unwrap();
    sqlx::query_scalar(
        "SELECT count(*) FROM pg_trigger t JOIN pg_inherits i ON i.inhrelid = t.tgrelid JOIN pg_class p ON p.oid = i.inhparent WHERE p.relname = 'command_receipts' AND t.tgname = 'yrreadback22_mismatch_trigger' AND NOT t.tgisinternal",
    )
    .fetch_one(&mut *conn)
    .await
    .unwrap()
}

async fn yc_install_deferred_receipt_mismatch(pool: &Pool) {
    let partitions = yc_receipt_partitions(pool).await;
    let mut conn = pool.raw().acquire().await.unwrap();
    sqlx::raw_sql(
        "DO $$ DECLARE r record; BEGIN FOR r IN SELECT inhrelid::regclass::text AS relation FROM pg_inherits WHERE inhparent = 'command_receipts'::regclass LOOP EXECUTE format('DROP TRIGGER IF EXISTS yrreadback22_mismatch_trigger ON %s', r.relation); END LOOP; END $$",
    )
    .execute(&mut *conn)
    .await
    .unwrap();
    sqlx::raw_sql("DROP TABLE IF EXISTS yrreadback22_witness")
        .execute(&mut *conn)
        .await
        .unwrap();
    sqlx::raw_sql("CREATE TABLE yrreadback22_witness(command_id TEXT PRIMARY KEY)")
        .execute(&mut *conn)
        .await
        .unwrap();
    sqlx::raw_sql(
        "CREATE OR REPLACE FUNCTION yrreadback22_mismatch_receipt() RETURNS trigger LANGUAGE plpgsql AS $$ BEGIN UPDATE command_receipts SET request_hash='yrreadback22-mismatch' WHERE command_id=NEW.command_id; INSERT INTO yrreadback22_witness(command_id) VALUES(NEW.command_id) ON CONFLICT (command_id) DO NOTHING; RETURN NULL; END; $$",
    )
    .execute(&mut *conn)
    .await
    .unwrap();
    sqlx::raw_sql(
        "DO $$ DECLARE r record; BEGIN FOR r IN SELECT inhrelid::regclass::text AS relation FROM pg_inherits WHERE inhparent = 'command_receipts'::regclass LOOP EXECUTE format('CREATE CONSTRAINT TRIGGER yrreadback22_mismatch_trigger AFTER INSERT ON %s DEFERRABLE INITIALLY DEFERRED FOR EACH ROW WHEN (NEW.command_id IN (''year-post-2202001'', ''year-post-2202001-probe'')) EXECUTE FUNCTION yrreadback22_mismatch_receipt()', r.relation); END LOOP; END $$",
    )
    .execute(&mut *conn)
    .await
    .unwrap();
    drop(conn);
    assert_eq!(
        yc_mismatch_trigger_count(pool).await,
        partitions.len() as i64
    );
}

async fn yc_drop_deferred_receipt_mismatch(pool: &Pool) {
    let partitions = yc_receipt_partitions(pool).await;
    assert_eq!(
        yc_mismatch_trigger_count(pool).await,
        partitions.len() as i64
    );
    let mut conn = pool.raw().acquire().await.unwrap();
    sqlx::raw_sql(
        "DO $$ DECLARE r record; BEGIN FOR r IN SELECT inhrelid::regclass::text AS relation FROM pg_inherits WHERE inhparent = 'command_receipts'::regclass LOOP EXECUTE format('DROP TRIGGER yrreadback22_mismatch_trigger ON %s', r.relation); END LOOP; END $$",
    )
    .execute(&mut *conn)
    .await
    .unwrap();
    drop(conn);
    assert_eq!(yc_mismatch_trigger_count(pool).await, 0);
    let mut conn = pool.raw().acquire().await.unwrap();
    sqlx::raw_sql("DROP FUNCTION yrreadback22_mismatch_receipt()")
        .execute(&mut *conn)
        .await
        .unwrap();
    sqlx::raw_sql("DROP TABLE yrreadback22_witness")
        .execute(&mut *conn)
        .await
        .unwrap();
}

async fn yc_mismatch_witness_count(pool: &Pool, key: &str) -> i64 {
    let mut conn = pool.raw().acquire().await.unwrap();
    sqlx::query_scalar("SELECT count(*) FROM yrreadback22_witness WHERE command_id=$1")
        .bind(key)
        .fetch_one(&mut *conn)
        .await
        .unwrap()
}

async fn yc_probe_receipt_committed(pool: &Pool, key: &str, record_id: &str) -> u64 {
    let mut conn = pool.raw().acquire().await.unwrap();
    let mut tx = conn.begin().await.unwrap();
    let result = sqlx::query(
        "INSERT INTO command_receipts(command_id,operation,actor_id,request_hash,record_id,result_json,created_at,authority_json) VALUES($1,$2,$3,$4,$5,$6,$7,$8)",
    )
    .bind(key)
    .bind("finance.year-close.post")
    .bind("checker-1")
    .bind(sha256_hex(key))
    .bind(record_id)
    .bind("{}")
    .bind(20_i64)
    .bind("{\"role\":\"finance_maker\",\"assignmentId\":\"assign-checker\",\"companyId\":\"co\",\"branchId\":null,\"departmentId\":null}")
    .execute(&mut *tx)
    .await
    .unwrap();
    let affected = result.rows_affected();
    tx.commit().await.unwrap();
    affected
}

async fn yc_receipt_hash(pool: &Pool, key: &str) -> String {
    let mut conn = pool.raw().acquire().await.unwrap();
    sqlx::query_scalar("SELECT request_hash FROM command_receipts WHERE command_id=$1")
        .bind(key)
        .fetch_one(&mut *conn)
        .await
        .unwrap()
}

#[tokio::test]
async fn year_closing_post_deferred_receipt_readback_rolls_back_then_retry_postgres() {
    fixture::with_database(4, |pool| async move {
        seed(&pool).await;
        let mut conn = pool.raw().acquire().await.unwrap();
        sqlx::query(
            "INSERT INTO company_fx_rates(id,company_id,currency,effective_date,currency_per_usd,confirmed_by,confirmed_at,note) VALUES('fx-thb-1','co','THB','2026-01-01',36,'maker-1',1,'')",
        )
        .execute(&mut *conn)
        .await
        .unwrap();
        drop(conn);
        let maker_actor = yc_actor("maker-1", "assign-maker");
        let checker_actor = yc_actor("checker-1", "assign-checker");
        let prepared = yc_prepare_once(
            &pool,
            &CommandKey::new("year-prepare-2202").unwrap(),
            &maker_actor,
            &yc_write_facts(),
            &yc_input("Fiscal year closing preparation evidence"),
        )
        .await
        .unwrap();
        assert_eq!(prepared.id, "year-closing-year-prepare-2202");
        assert_eq!(prepared.status, "draft");
        assert_eq!(prepared.version, 1);
        assert_eq!(prepared.profit_minor, 5000);
        let draft = closing_row(&pool, &prepared.id).await;
        assert_eq!(draft["status"], "draft");
        assert!(draft["journal_id"].is_null());
        assert_eq!(fiscal_journal_count(&pool).await, 0);
        let post_key = CommandKey::new("year-post-2202001").unwrap();
        assert_eq!(
            yc_suppressed_counts(&pool, post_key.as_str()).await,
            (0, 0, 0, 0)
        );
        yc_install_deferred_receipt_mismatch(&pool).await;
        let probe_key = CommandKey::new("year-post-2202001-probe").unwrap();
        assert_eq!(
            yc_probe_receipt_committed(&pool, probe_key.as_str(), &prepared.id).await,
            1
        );
        assert_eq!(
            yc_mismatch_witness_count(&pool, probe_key.as_str()).await,
            1
        );
        assert_eq!(
            yc_receipt_hash(&pool, probe_key.as_str()).await,
            "yrreadback22-mismatch"
        );
        let other_key = CommandKey::new("year-post-2202001-other").unwrap();
        assert_eq!(
            yc_probe_receipt_committed(&pool, other_key.as_str(), &prepared.id).await,
            1
        );
        assert_eq!(
            yc_mismatch_witness_count(&pool, other_key.as_str()).await,
            0
        );
        assert_eq!(
            yc_receipt_hash(&pool, other_key.as_str()).await,
            sha256_hex(other_key.as_str())
        );
        let mut conn = pool.raw().acquire().await.unwrap();
        sqlx::query("DELETE FROM command_receipts WHERE command_id IN ($1, $2)")
            .bind(probe_key.as_str())
            .bind(other_key.as_str())
            .execute(&mut *conn)
            .await
            .unwrap();
        sqlx::query("DELETE FROM yrreadback22_witness WHERE command_id=$1")
            .bind(probe_key.as_str())
            .execute(&mut *conn)
            .await
            .unwrap();
        drop(conn);
        let failed = yc_decide_once(
            &pool,
            &post_key,
            &checker_actor,
            &yc_approve_facts(),
            &prepared.id,
            "post",
            &yc_decision(1, "Independent review posted the fiscal closing"),
        )
        .await;
        let failed_error = failed.as_ref().err().unwrap();
        assert_eq!(
            error_code(failed_error),
            "FINANCE_YEAR_CLOSING_COMMAND_UNAVAILABLE"
        );
        assert_eq!(
            error_message(failed_error),
            "The year closing command is unavailable."
        );
        match failed_error {
            PgTransactionError::Business(error) => {
                assert_eq!(error.kind, FailureKind::Unavailable);
                assert_eq!(error.code, "FINANCE_YEAR_CLOSING_COMMAND_UNAVAILABLE");
            }
            PgTransactionError::Persistence(_) => {
                panic!("deferred receipt readback failure must be business UNAVAILABLE")
            }
        }
        assert_eq!(
            yc_mismatch_witness_count(&pool, post_key.as_str()).await,
            0
        );
        let after_failure = closing_row(&pool, &prepared.id).await;
        assert_eq!(after_failure, draft);
        assert_eq!(after_failure["status"], "draft");
        assert_eq!(after_failure["version"].as_i64(), Some(1));
        assert!(after_failure["journal_id"].is_null());
        assert_eq!(fiscal_journal_count(&pool).await, 0);
        assert_eq!(money_snapshot_count(&pool, &prepared.id).await, 0);
        assert_eq!(
            yc_suppressed_counts(&pool, post_key.as_str()).await,
            (0, 0, 0, 0)
        );
        yc_drop_deferred_receipt_mismatch(&pool).await;
        let posted = yc_decide_once(
            &pool,
            &post_key,
            &checker_actor,
            &yc_approve_facts(),
            &prepared.id,
            "post",
            &yc_decision(1, "Independent review posted the fiscal closing"),
        )
        .await
        .unwrap();
        assert_eq!(posted.id, prepared.id);
        assert_eq!(posted.status, "posted");
        assert_eq!(posted.version, 2);
        assert_eq!(posted.profit_minor, 5000);
        assert_eq!(
            posted.journal_id.as_deref(),
            Some("journal-year-post-2202001")
        );
        let row = closing_row(&pool, &prepared.id).await;
        assert_eq!(row["status"], "posted");
        assert_eq!(row["version"].as_i64(), Some(2));
        assert_eq!(row["reviewed_by"], "checker-1");
        assert_eq!(row["journal_id"], "journal-year-post-2202001");
        assert_eq!(fiscal_journal_count(&pool).await, 1);
        assert_eq!(money_snapshot_count(&pool, &prepared.id).await, 1);
        assert_eq!(
            yc_suppressed_counts(&pool, post_key.as_str()).await,
            (1, 1, 1, 1)
        );
        let mut conn = pool.raw().acquire().await.unwrap();
        let lines: Vec<(String, i64, i64)> = sqlx::query_as(
            "SELECT account_id,debit_minor,credit_minor FROM finance_journal_lines WHERE journal_id=$1 ORDER BY ordinal",
        )
        .bind(posted.journal_id.as_deref().unwrap())
        .fetch_all(&mut *conn)
        .await
        .unwrap();
        assert_eq!(
            lines,
            vec![
                ("acc-revenue".to_owned(), 7000, 0),
                ("acc-expense".to_owned(), 0, 2000),
                ("acc-capital".to_owned(), 0, 5000),
            ]
        );
    })
    .await;
}
