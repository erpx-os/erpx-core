#![allow(dead_code)]
#[path = "support.rs"]
mod fixture;

use erpx_finance_server::public::finance_statement_package::{
    DecideStatementPackageParams, DecidedStatementResult, FinanceStatementPackageActor,
    FinanceStatementPackageFacts, PreparedStatementResult, ReportingDecisionInput,
    StatementPackageInput, decide_statement_package, lock_finance_statement_package_command_sources,
    prepare_statement_package,
};
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, MigrationTrack, PgTransactionError, load_migrations, migrate_database,
};
use erpx_platform_shared_server::public::{BusinessError, CommandKey};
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
