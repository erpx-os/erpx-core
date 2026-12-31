#![allow(dead_code)]
#[path = "support.rs"]
mod fixture;

use erpx_finance_server::public::finance_billing_correction_command::{
    BillingCorrectionDecisionInput, BillingCorrectionInput, BillingRevisionBillingInput,
    FinanceBillingCorrectionCommandActor, FinanceBillingCorrectionCommandFacts,
    lock_finance_billing_correction_command_sources, post_billing_correction,
    prepare_billing_correction, reject_billing_correction,
};
use erpx_finance_server::public::finance_business_contract_command::{
    BusinessBillingInput, FinanceBusinessContractCommandActor,
    FinanceBusinessContractCommandFacts, PreparedBusinessBillingResult,
    lock_finance_business_contract_command_sources, prepare_business_billing,
};
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, MigrationTrack, PgTransactionError, load_migrations, migrate_database,
};
use erpx_platform_shared_server::public::{BusinessError, CommandKey};
use sqlx::Connection;

type Error = PgTransactionError<BusinessError>;
type Pool = DatabasePool;
type Counts = (i64, i64, i64, i64, i64, i64);

const CONTENT: &str = r#"{"chartId":"ch-1","partyId":"cust-1","number":"C-1","name":"Contract","currency":"THB","startDate":"2026-01-01","endDate":"2026-12-31","reason":"Seed reason","cycle":"once","pricing":{"kind":"flat","amount":"100.00"},"receivableAccountId":"acc-rec","deferredAccountId":"acc-def","taxBps":0,"dimensions":{},"obligations":[{"key":"svc","name":"Service","standalonePrice":"100.00","revenueAccountId":"acc-rev","mode":"point","milestones":[]}]}"#;

fn maker() -> FinanceBillingCorrectionCommandActor {
    FinanceBillingCorrectionCommandActor {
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

fn approver() -> FinanceBillingCorrectionCommandActor {
    FinanceBillingCorrectionCommandActor {
        user_id: "approver-1".to_owned(),
        assignment_id: "assign-approver".to_owned(),
        role: "finance_approver".to_owned(),
        authority: None,
        iam: None,
        company_id: "co".to_owned(),
        branch_id: None,
        department_id: None,
        person_user_ids: Vec::new(),
    }
}

fn write_facts() -> FinanceBillingCorrectionCommandFacts {
    FinanceBillingCorrectionCommandFacts {
        has_write_permission: true,
        has_approve_permission: false,
        purchased: true,
        enforcement_disabled: false,
    }
}

fn approve_facts() -> FinanceBillingCorrectionCommandFacts {
    FinanceBillingCorrectionCommandFacts {
        has_write_permission: false,
        has_approve_permission: true,
        purchased: true,
        enforcement_disabled: false,
    }
}

fn correction_input() -> BillingCorrectionInput {
    BillingCorrectionInput {
        expected_version: 1,
        invoice_expected_version: 2,
        billing: BillingRevisionBillingInput {
            month: None,
            invoice_date: "2026-06-15".to_owned(),
            due_date: "2026-07-15".to_owned(),
            usage_units: 0,
            usage_evidence: String::new(),
        },
        pricing: None,
        obligations: None,
        reason: "Reviewed correction".to_owned(),
        number: "CREDIT-1".to_owned(),
        period_id: "per-1".to_owned(),
        entry_date: "2026-06-15".to_owned(),
    }
}

fn error_code(error: &Error) -> &'static str {
    match error {
        PgTransactionError::Business(error) => error.code,
        PgTransactionError::Persistence(_) => "PERSISTENCE",
    }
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
         ('co','company','co','Co',NULL,'co',NULL,'active',1); \
         INSERT INTO finance_company_tools(company_id,tool,enabled,changed_by,reason,updated_at) VALUES \
         ('co','business_contracts',1,'maker-1','seed',0); \
         INSERT INTO finance_parties(id,company_id,kind,code,name,currency,created_at,updated_at) VALUES \
         ('cust-1','co','customer','C1','Customer','THB',0,0), \
         ('cust-2','co','customer','C2','Other customer','THB',0,0); \
         INSERT INTO finance_charts(id,company_id,name,base_currency,status,created_by,created_at,updated_at) VALUES \
         ('ch-1','co','Chart','THB','active','maker-1',0,0); \
         INSERT INTO finance_accounts(id,chart_id,company_id,code,name,category,currency,control_kind,status,created_at,updated_at) VALUES \
         ('acc-rec','ch-1','co','110','Receivable','asset','THB','receivable','active',0,0), \
         ('acc-def','ch-1','co','210','Deferred','liability','THB','none','active',0,0), \
         ('acc-rev','ch-1','co','400','Revenue','revenue','THB','none','active',0,0); \
         INSERT INTO finance_periods(id,company_id,name,start_date,end_date,created_at) VALUES \
         ('per-1','co','P1','2026-01-01','2026-12-31',0);",
    )
    .execute(pool.raw())
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO finance_business_contracts(id,company_id,root_id,number,name,chart_id,party_id,start_date,end_date,edition,version,status,content_json,source_hash,prepared_by,reason,created_at,updated_at) VALUES \
         ('contract-1','co','contract-1','C-1','Contract','ch-1','cust-1','2026-01-01','2026-12-31',1,3,'active',$1,'contract-hash','maker-1','Seed reason',0,0)",
    )
    .bind(CONTENT)
    .execute(pool.raw())
    .await
    .unwrap();
    sqlx::raw_sql(
        "INSERT INTO finance_journals(id,company_id,chart_id,period_id,journal_number,entry_date,currency,fx_rate_micros,source_type,source_id,status,created_by,posted_by,posted_at,created_at,updated_at) VALUES \
         ('jrn-inv-1','co','ch-1','per-1','J-1','2026-01-15','THB',1000000,'invoice','inv-1','posted','maker-1','maker-1',1,1,1); \
         INSERT INTO finance_journal_lines(id,journal_id,account_id,debit_minor,credit_minor,base_debit_minor,base_credit_minor,ordinal) VALUES \
         ('ln-1','jrn-inv-1','acc-rec',10000,0,10000,0,0), \
         ('ln-2','jrn-inv-1','acc-def',0,10000,0,10000,1); \
         INSERT INTO finance_invoices(id,company_id,party_id,kind,invoice_number,invoice_date,due_date,currency,subtotal_minor,tax_minor,total_minor,outstanding_minor,base_total_minor,base_outstanding_minor,fx_rate_micros,debit_account_id,credit_account_id,status,journal_id,version,created_by,created_at,updated_at) VALUES \
         ('inv-1','co','cust-1','receivable','INV-1','2026-01-15','2026-01-31','THB',10000,0,10000,6000,10000,6000,1000000,'acc-rec','acc-def','partially_paid','jrn-inv-1',2,'maker-1',1,1); \
         INSERT INTO finance_business_billing_runs(id,company_id,contract_id,root_id,contract_version,billing_key,service_from,service_to,input_json,result_json,source_hash,invoice_id,invoice_version,created_by,created_at,no_charge_status,parent_run_id,parent_version,bill_edition,contract_content_json,revision_reason) VALUES \
         ('bill-1','co','contract-1','contract-1',3,'once','2026-01-01','2026-12-31','{\"invoiceDate\":\"2026-01-15\",\"dueDate\":\"2026-01-31\",\"usageUnits\":0,\"usageEvidence\":\"\"}','{\"subtotal\":\"100.00\",\"tax\":\"0.00\"}','bill-hash','inv-1',2,'maker-1',1,NULL,NULL,NULL,1,NULL,NULL)",
    )
    .execute(pool.raw())
    .await
    .unwrap();
}

const COUNTS_SQL: &str = "SELECT (SELECT count(*) FROM finance_billing_corrections),(SELECT count(*) FROM finance_journals),(SELECT count(*) FROM finance_journal_lines),(SELECT count(*) FROM finance_invoices),(SELECT count(*) FROM finance_refund_obligations),(SELECT count(*) FROM command_receipts)";

async fn baseline_counts(pool: &Pool) -> Counts {
    sqlx::query_as(COUNTS_SQL)
        .fetch_one(pool.raw())
        .await
        .unwrap()
}

async fn counts_in_tx(tx: &mut sqlx::Transaction<'_, sqlx::Postgres>) -> Counts {
    sqlx::query_as(COUNTS_SQL)
        .fetch_one(&mut **tx)
        .await
        .unwrap()
}

#[tokio::test]
async fn billing_party_mismatch_postgres_legs() {
    fixture::with_database(4, |pool| async move {
        seed(&pool).await;
        let base = baseline_counts(&pool).await;
        {
            let mut conn = pool.raw().acquire().await.unwrap();
            let mut tx = conn
                .begin_with("BEGIN ISOLATION LEVEL SERIALIZABLE")
                .await
                .unwrap();
            lock_finance_billing_correction_command_sources(&mut tx)
                .await
                .unwrap();
            let prepared = prepare_billing_correction(
                &mut tx,
                &maker(),
                &write_facts(),
                &CommandKey::new("billtest0306-prep-001").unwrap(),
                "bill-1",
                &correction_input(),
                10,
            )
            .await
            .unwrap();
            assert_eq!(prepared.status, "draft");
            assert_eq!(prepared.version, 1);
            assert_eq!(prepared.credit_total, "100.00");
            let counts = counts_in_tx(&mut tx).await;
            assert_eq!(counts.0, base.0 + 1);
            assert_eq!(counts.1, base.1);
            assert_eq!(counts.2, base.2);
            assert_eq!(counts.3, base.3);
            assert_eq!(counts.4, base.4);
            let after = counts_in_tx(&mut tx).await;
            assert_eq!(after.5, base.5 + 1);
            let (runs_type, journals_type, runs_len, journals_len, journal_0, journal_1): (
                String,
                String,
                i64,
                i64,
                String,
                String,
            ) = sqlx::query_as(
                "SELECT jsonb_typeof(source_json::jsonb->'runs'),jsonb_typeof(source_json::jsonb->'journals'),jsonb_array_length(source_json::jsonb->'runs')::bigint,jsonb_array_length(source_json::jsonb->'journals')::bigint,(source_json::jsonb->'journals')->>0,(source_json::jsonb->'journals')->>1 FROM finance_billing_corrections WHERE id=$1",
            )
            .bind(&prepared.id)
            .fetch_one(&mut *tx)
            .await
            .unwrap();
            assert_eq!(runs_type, "array");
            assert_eq!(journals_type, "array");
            assert_eq!(runs_len, 0);
            assert_eq!(journals_len, 2);
            assert_eq!(journal_0, "jrn-inv-1");
            assert_eq!(journal_1, "jrn-inv-1");
            let replayed = prepare_billing_correction(
                &mut tx,
                &maker(),
                &write_facts(),
                &CommandKey::new("billtest0306-prep-001").unwrap(),
                "bill-1",
                &correction_input(),
                10,
            )
            .await
            .unwrap();
            assert_eq!(replayed.id, prepared.id);
            assert_eq!(replayed.status, prepared.status);
            assert_eq!(replayed.version, prepared.version);
            assert_eq!(replayed.credit_total, prepared.credit_total);
            assert_eq!(replayed.source_hash, prepared.source_hash);
            assert_eq!(counts_in_tx(&mut tx).await, after);
            tx.rollback().await.unwrap();
        }
        assert_eq!(baseline_counts(&pool).await, base);
        {
            let mut conn = pool.raw().acquire().await.unwrap();
            let mut tx = conn
                .begin_with("BEGIN ISOLATION LEVEL SERIALIZABLE")
                .await
                .unwrap();
            lock_finance_billing_correction_command_sources(&mut tx)
                .await
                .unwrap();
            sqlx::raw_sql(
                "INSERT INTO finance_journals(id,company_id,chart_id,period_id,journal_number,entry_date,currency,fx_rate_micros,source_type,source_id,status,created_by,posted_by,posted_at,created_at,updated_at) VALUES \
                 ('jrn-rec-1','co','ch-1','per-1','J-R1','2026-02-01','THB',1000000,'business_recognition','rec-1','posted','approver-1','approver-1',2,2,2); \
                 INSERT INTO finance_journal_lines(id,journal_id,account_id,debit_minor,credit_minor,base_debit_minor,base_credit_minor,ordinal) VALUES \
                 ('ln-rec-1a','jrn-rec-1','acc-def',4000,0,4000,0,0), \
                 ('ln-rec-1b','jrn-rec-1','acc-rev',0,4000,0,4000,1); \
                 INSERT INTO finance_recognition_runs(id,company_id,billing_run_id,item_key,due_date,entry_date,period_id,amount_minor,account_id,status,version,source_hash,journal_id,reviewed_by,prepared_by,reason,created_at,updated_at) VALUES \
                 ('rec-1','co','bill-1','svc-r1','2026-02-01','2026-02-01','per-1',4000,'acc-rev','posted',2,'rec-hash-1','jrn-rec-1','approver-1','maker-1','Posted recognition',1,2)",
            )
            .execute(&mut *tx)
            .await
            .unwrap();
            let seeded = counts_in_tx(&mut tx).await;
            assert_eq!(seeded.1, base.1 + 1);
            assert_eq!(seeded.2, base.2 + 2);
            let prepared = prepare_billing_correction(
                &mut tx,
                &maker(),
                &write_facts(),
                &CommandKey::new("billtest0306-prep-004").unwrap(),
                "bill-1",
                &correction_input(),
                10,
            )
            .await
            .unwrap();
            assert_eq!(prepared.status, "draft");
            assert_eq!(prepared.version, 1);
            assert_eq!(prepared.credit_total, "100.00");
            let counts = counts_in_tx(&mut tx).await;
            assert_eq!(counts.0, base.0 + 1);
            assert_eq!(counts.1, seeded.1);
            assert_eq!(counts.2, seeded.2);
            assert_eq!(counts.3, base.3);
            assert_eq!(counts.4, base.4);
            assert_eq!(counts.5, base.5 + 1);
            let (runs_type, journals_type, runs_len, journals_len, run_0, journal_0, journal_1, journal_2, journal_3): (
                String,
                String,
                i64,
                i64,
                String,
                String,
                String,
                String,
                String,
            ) = sqlx::query_as(
                "SELECT jsonb_typeof(source_json::jsonb->'runs'),jsonb_typeof(source_json::jsonb->'journals'),jsonb_array_length(source_json::jsonb->'runs')::bigint,jsonb_array_length(source_json::jsonb->'journals')::bigint,(source_json::jsonb->'runs')->>0,(source_json::jsonb->'journals')->>0,(source_json::jsonb->'journals')->>1,(source_json::jsonb->'journals')->>2,(source_json::jsonb->'journals')->>3 FROM finance_billing_corrections WHERE id=$1",
            )
            .bind(&prepared.id)
            .fetch_one(&mut *tx)
            .await
            .unwrap();
            assert_eq!(runs_type, "array");
            assert_eq!(journals_type, "array");
            assert_eq!(runs_len, 1);
            assert_eq!(journals_len, 4);
            assert_eq!(run_0, "rec-1");
            assert_eq!(journal_0, "jrn-inv-1");
            assert_eq!(journal_1, "jrn-inv-1");
            assert_eq!(journal_2, "jrn-rec-1");
            assert_eq!(journal_3, "jrn-rec-1");
            tx.rollback().await.unwrap();
        }
        assert_eq!(baseline_counts(&pool).await, base);
        {
            let mut conn = pool.raw().acquire().await.unwrap();
            let mut tx = conn
                .begin_with("BEGIN ISOLATION LEVEL SERIALIZABLE")
                .await
                .unwrap();
            lock_finance_billing_correction_command_sources(&mut tx)
                .await
                .unwrap();
            sqlx::raw_sql(
                "INSERT INTO finance_journals(id,company_id,chart_id,period_id,journal_number,entry_date,currency,fx_rate_micros,source_type,source_id,status,created_by,posted_by,posted_at,created_at,updated_at) VALUES \
                 ('jrn-rec-1','co','ch-1','per-1','J-R1','2026-02-01','THB',1000000,'business_recognition','rec-1','posted','approver-1','approver-1',2,2,2), \
                 ('jrn-rec-2','co','ch-1','per-1','J-R2','2026-03-01','THB',1000000,'business_recognition','rec-2','posted','approver-1','approver-1',3,3,3); \
                 INSERT INTO finance_journal_lines(id,journal_id,account_id,debit_minor,credit_minor,base_debit_minor,base_credit_minor,ordinal) VALUES \
                 ('ln-rec-1a','jrn-rec-1','acc-def',4000,0,4000,0,0), \
                 ('ln-rec-1b','jrn-rec-1','acc-rev',0,4000,0,4000,1), \
                 ('ln-rec-2a','jrn-rec-2','acc-def',6000,0,6000,0,0), \
                 ('ln-rec-2b','jrn-rec-2','acc-rev',0,6000,0,6000,1); \
                 INSERT INTO finance_recognition_runs(id,company_id,billing_run_id,item_key,due_date,entry_date,period_id,amount_minor,account_id,status,version,source_hash,journal_id,reviewed_by,prepared_by,reason,created_at,updated_at) VALUES \
                 ('rec-1','co','bill-1','svc-r1','2026-02-01','2026-02-01','per-1',4000,'acc-rev','posted',2,'rec-hash-1','jrn-rec-1','approver-1','maker-1','Posted recognition',1,2), \
                 ('rec-2','co','bill-1','svc-r2','2026-03-01','2026-03-01','per-1',6000,'acc-rev','posted',2,'rec-hash-2','jrn-rec-2','approver-1','maker-1','Posted recognition',1,3)",
            )
            .execute(&mut *tx)
            .await
            .unwrap();
            let seeded = counts_in_tx(&mut tx).await;
            assert_eq!(seeded.1, base.1 + 2);
            assert_eq!(seeded.2, base.2 + 4);
            let prepared = prepare_billing_correction(
                &mut tx,
                &maker(),
                &write_facts(),
                &CommandKey::new("billtest0306-prep-005").unwrap(),
                "bill-1",
                &correction_input(),
                10,
            )
            .await
            .unwrap();
            assert_eq!(prepared.status, "draft");
            assert_eq!(prepared.version, 1);
            assert_eq!(prepared.credit_total, "100.00");
            let counts = counts_in_tx(&mut tx).await;
            assert_eq!(counts.0, base.0 + 1);
            assert_eq!(counts.1, seeded.1);
            assert_eq!(counts.2, seeded.2);
            assert_eq!(counts.3, base.3);
            assert_eq!(counts.4, base.4);
            assert_eq!(counts.5, base.5 + 1);
            let (runs_type, journals_type, runs_len, journals_len, run_0, run_1, journal_0, journal_1, journal_2, journal_3, journal_4, journal_5): (
                String,
                String,
                i64,
                i64,
                String,
                String,
                String,
                String,
                String,
                String,
                String,
                String,
            ) = sqlx::query_as(
                "SELECT jsonb_typeof(source_json::jsonb->'runs'),jsonb_typeof(source_json::jsonb->'journals'),jsonb_array_length(source_json::jsonb->'runs')::bigint,jsonb_array_length(source_json::jsonb->'journals')::bigint,(source_json::jsonb->'runs')->>0,(source_json::jsonb->'runs')->>1,(source_json::jsonb->'journals')->>0,(source_json::jsonb->'journals')->>1,(source_json::jsonb->'journals')->>2,(source_json::jsonb->'journals')->>3,(source_json::jsonb->'journals')->>4,(source_json::jsonb->'journals')->>5 FROM finance_billing_corrections WHERE id=$1",
            )
            .bind(&prepared.id)
            .fetch_one(&mut *tx)
            .await
            .unwrap();
            assert_eq!(runs_type, "array");
            assert_eq!(journals_type, "array");
            assert_eq!(runs_len, 2);
            assert_eq!(journals_len, 6);
            assert_eq!(run_0, "rec-1");
            assert_eq!(run_1, "rec-2");
            assert_eq!(journal_0, "jrn-inv-1");
            assert_eq!(journal_1, "jrn-inv-1");
            assert_eq!(journal_2, "jrn-rec-1");
            assert_eq!(journal_3, "jrn-rec-1");
            assert_eq!(journal_4, "jrn-rec-2");
            assert_eq!(journal_5, "jrn-rec-2");
            tx.rollback().await.unwrap();
        }
        assert_eq!(baseline_counts(&pool).await, base);
        {
            let mut conn = pool.raw().acquire().await.unwrap();
            let mut tx = conn
                .begin_with("BEGIN ISOLATION LEVEL SERIALIZABLE")
                .await
                .unwrap();
            lock_finance_billing_correction_command_sources(&mut tx)
                .await
                .unwrap();
            sqlx::query("UPDATE finance_invoices SET party_id='cust-2' WHERE id='inv-1'")
                .execute(&mut *tx)
                .await
                .unwrap();
            let error = prepare_billing_correction(
                &mut tx,
                &maker(),
                &write_facts(),
                &CommandKey::new("billtest0306-prep-002").unwrap(),
                "bill-1",
                &correction_input(),
                10,
            )
            .await
            .err()
            .unwrap();
            assert_eq!(error_code(&error), "BILLING_POSTED_SOURCE_CHANGED");
            assert_eq!(counts_in_tx(&mut tx).await, base);
            tx.rollback().await.unwrap();
        }
        assert_eq!(baseline_counts(&pool).await, base);
        {
            let mut conn = pool.raw().acquire().await.unwrap();
            let mut tx = conn
                .begin_with("BEGIN ISOLATION LEVEL SERIALIZABLE")
                .await
                .unwrap();
            lock_finance_billing_correction_command_sources(&mut tx)
                .await
                .unwrap();
            let prepared = prepare_billing_correction(
                &mut tx,
                &maker(),
                &write_facts(),
                &CommandKey::new("billtest0402-prep-001").unwrap(),
                "bill-1",
                &correction_input(),
                10,
            )
            .await
            .unwrap();
            assert_eq!(prepared.status, "draft");
            assert_eq!(prepared.version, 1);
            let after_prepare = counts_in_tx(&mut tx).await;
            assert_eq!(after_prepare.0, base.0 + 1);
            let rejected = reject_billing_correction(
                &mut tx,
                &approver(),
                &approve_facts(),
                &CommandKey::new("billtest0402-rej-001").unwrap(),
                &prepared.id,
                &BillingCorrectionDecisionInput {
                    expected_version: 1,
                    reason: "Reviewed and rejected".to_owned(),
                },
                20,
            )
            .await
            .unwrap();
            assert_eq!(rejected.id, prepared.id);
            assert_eq!(rejected.status, "rejected");
            assert_eq!(rejected.version, 2);
            let after_reject = counts_in_tx(&mut tx).await;
            assert_eq!(after_reject.0, after_prepare.0);
            assert_eq!(after_reject.1, base.1);
            assert_eq!(after_reject.2, base.2);
            assert_eq!(after_reject.3, base.3);
            assert_eq!(after_reject.4, base.4);
            assert_eq!(after_reject.5, after_prepare.5 + 1);
            let status: String = sqlx::query_scalar(
                "SELECT status FROM finance_billing_corrections WHERE id=$1",
            )
            .bind(&prepared.id)
            .fetch_one(&mut *tx)
            .await
            .unwrap();
            assert_eq!(status, "rejected");
            tx.rollback().await.unwrap();
        }
        assert_eq!(baseline_counts(&pool).await, base);
        {
            let mut conn = pool.raw().acquire().await.unwrap();
            let mut tx = conn
                .begin_with("BEGIN ISOLATION LEVEL SERIALIZABLE")
                .await
                .unwrap();
            lock_finance_billing_correction_command_sources(&mut tx)
                .await
                .unwrap();
            let prepared = prepare_billing_correction(
                &mut tx,
                &maker(),
                &write_facts(),
                &CommandKey::new("billtest0306-prep-003").unwrap(),
                "bill-1",
                &correction_input(),
                10,
            )
            .await
            .unwrap();
            let after_prepare = counts_in_tx(&mut tx).await;
            assert_eq!(after_prepare.0, base.0 + 1);
            sqlx::query("UPDATE finance_invoices SET party_id='cust-2' WHERE id='inv-1'")
                .execute(&mut *tx)
                .await
                .unwrap();
            let error = post_billing_correction(
                &mut tx,
                &approver(),
                &approve_facts(),
                &CommandKey::new("billtest0306-post-001").unwrap(),
                &prepared.id,
                &BillingCorrectionDecisionInput {
                    expected_version: 1,
                    reason: "Reviewed and approved".to_owned(),
                },
                20,
            )
            .await
            .err()
            .unwrap();
            assert_eq!(error_code(&error), "BILLING_POSTED_SOURCE_CHANGED");
            assert_eq!(counts_in_tx(&mut tx).await, after_prepare);
            let status: String = sqlx::query_scalar(
                "SELECT status FROM finance_billing_corrections WHERE id=$1",
            )
            .bind(&prepared.id)
            .fetch_one(&mut *tx)
            .await
            .unwrap();
            assert_eq!(status, "draft");
            tx.rollback().await.unwrap();
        }
        assert_eq!(baseline_counts(&pool).await, base);
        {
            let mut conn = pool.raw().acquire().await.unwrap();
            let mut tx = conn
                .begin_with("BEGIN ISOLATION LEVEL SERIALIZABLE")
                .await
                .unwrap();
            lock_finance_billing_correction_command_sources(&mut tx)
                .await
                .unwrap();
            let prepared = prepare_billing_correction(
                &mut tx,
                &maker(),
                &write_facts(),
                &CommandKey::new("billtest0502-prep-001").unwrap(),
                "bill-1",
                &correction_input(),
                10,
            )
            .await
            .unwrap();
            assert_eq!(prepared.status, "draft");
            assert_eq!(prepared.version, 1);
            let after_prepare = counts_in_tx(&mut tx).await;
            assert_eq!(after_prepare.0, base.0 + 1);
            assert_eq!(after_prepare.5, base.5 + 1);
            sqlx::query(
                "INSERT INTO money_transaction_snapshots(company_id,source_type,source_id,amount_kind,transaction_date,currency,currency_scale,amount_units,usd_units,fx_rate_id,used_latest_fallback,captured_at) VALUES('co','finance_invoice','inv-1','total','2026-01-15'::date,'THB',2,10000::numeric,10000::numeric,NULL,false,1)",
            )
            .execute(&mut *tx)
            .await
            .unwrap();
            sqlx::raw_sql("SAVEPOINT fx_failure_guard")
                .execute(&mut *tx)
                .await
                .unwrap();
            let error = post_billing_correction(
                &mut tx,
                &approver(),
                &approve_facts(),
                &CommandKey::new("billtest0502-post-001").unwrap(),
                &prepared.id,
                &BillingCorrectionDecisionInput {
                    expected_version: 1,
                    reason: "Reviewed and approved".to_owned(),
                },
                20,
            )
            .await
            .err()
            .unwrap();
            assert_eq!(error_code(&error), "MANUAL_RATE_REQUIRED");
            sqlx::raw_sql("ROLLBACK TO SAVEPOINT fx_failure_guard")
                .execute(&mut *tx)
                .await
                .unwrap();
            sqlx::raw_sql("RELEASE SAVEPOINT fx_failure_guard")
                .execute(&mut *tx)
                .await
                .unwrap();
            assert_eq!(counts_in_tx(&mut tx).await, after_prepare);
            let (status, version): (String, i64) = sqlx::query_as(
                "SELECT status,version::bigint FROM finance_billing_corrections WHERE id=$1",
            )
            .bind(&prepared.id)
            .fetch_one(&mut *tx)
            .await
            .unwrap();
            assert_eq!(status, "draft");
            assert_eq!(version, 1);
            let (inv_status, inv_outstanding, inv_base_outstanding, inv_version): (
                String,
                i64,
                i64,
                i64,
            ) = sqlx::query_as(
                "SELECT status,outstanding_minor,base_outstanding_minor,version::bigint FROM finance_invoices WHERE id='inv-1'",
            )
            .fetch_one(&mut *tx)
            .await
            .unwrap();
            assert_eq!(inv_status, "partially_paid");
            assert_eq!(inv_outstanding, 6000);
            assert_eq!(inv_base_outstanding, 6000);
            assert_eq!(inv_version, 2);
            let receipt_count: i64 = sqlx::query_scalar(
                "SELECT count(*)::bigint FROM command_receipts WHERE command_id='billtest0502-post-001'",
            )
            .fetch_one(&mut *tx)
            .await
            .unwrap();
            assert_eq!(receipt_count, 0);
            let replacement_receipt_count: i64 = sqlx::query_scalar(
                "SELECT count(*)::bigint FROM command_receipts WHERE command_id='billtest0502-post-001:replacement'",
            )
            .fetch_one(&mut *tx)
            .await
            .unwrap();
            assert_eq!(replacement_receipt_count, 0);
            let replacement_post_receipt_count: i64 = sqlx::query_scalar(
                "SELECT count(*)::bigint FROM command_receipts WHERE command_id='billtest0502-post-001:replacement-post'",
            )
            .fetch_one(&mut *tx)
            .await
            .unwrap();
            assert_eq!(replacement_post_receipt_count, 0);
            let evidence_count: i64 = sqlx::query_scalar(
                "SELECT count(*)::bigint FROM decision_evidence WHERE command_id='billtest0502-post-001'",
            )
            .fetch_one(&mut *tx)
            .await
            .unwrap();
            assert_eq!(evidence_count, 0);
            let reversal_count: i64 = sqlx::query_scalar(
                "SELECT count(*)::bigint FROM money_transaction_snapshots WHERE source_type='finance_billing_correction' AND source_id=$1 AND amount_kind='credit_total'",
            )
            .bind(&prepared.id)
            .fetch_one(&mut *tx)
            .await
            .unwrap();
            assert_eq!(reversal_count, 0);
            let refund_count: i64 = sqlx::query_scalar(
                "SELECT count(*)::bigint FROM finance_refund_obligations WHERE billing_correction_id=$1",
            )
            .bind(&prepared.id)
            .fetch_one(&mut *tx)
            .await
            .unwrap();
            assert_eq!(refund_count, 0);
            let notification_count: i64 = sqlx::query_scalar(
                "SELECT count(*)::bigint FROM staff_notifications WHERE record_type='refund' AND record_id=$1",
            )
            .bind(format!("refund-{}", prepared.id))
            .fetch_one(&mut *tx)
            .await
            .unwrap();
            assert_eq!(notification_count, 0);
            sqlx::query(
                "INSERT INTO company_fx_rates(id,company_id,currency,effective_date,currency_per_usd,confirmed_by,confirmed_at,note) VALUES('fx-billtest0502','co','THB','2026-01-01',36,'maker-1',1,'')",
            )
            .execute(&mut *tx)
            .await
            .unwrap();
            let posted = post_billing_correction(
                &mut tx,
                &approver(),
                &approve_facts(),
                &CommandKey::new("billtest0502-post-001").unwrap(),
                &prepared.id,
                &BillingCorrectionDecisionInput {
                    expected_version: 1,
                    reason: "Reviewed and approved".to_owned(),
                },
                20,
            )
            .await
            .unwrap();
            assert_eq!(posted.id, prepared.id);
            assert_eq!(posted.status, "posted");
            assert_eq!(posted.version, 2);
            assert_eq!(posted.credited_minor, 6000);
            assert_eq!(posted.refund_minor, 4000);
            assert_eq!(posted.refund_id, Some(format!("refund-{}", prepared.id)));
            let posted_counts = counts_in_tx(&mut tx).await;
            assert_eq!(posted_counts.4, base.4 + 1);
            assert!(posted_counts.5 > after_prepare.5);
            let replayed = post_billing_correction(
                &mut tx,
                &approver(),
                &approve_facts(),
                &CommandKey::new("billtest0502-post-001").unwrap(),
                &prepared.id,
                &BillingCorrectionDecisionInput {
                    expected_version: 1,
                    reason: "Reviewed and approved".to_owned(),
                },
                20,
            )
            .await
            .unwrap();
            assert_eq!(replayed.id, posted.id);
            assert_eq!(replayed.status, posted.status);
            assert_eq!(replayed.version, posted.version);
            assert_eq!(replayed.credit_journal_id, posted.credit_journal_id);
            assert_eq!(replayed.replacement_bill_id, posted.replacement_bill_id);
            assert_eq!(replayed.credited_minor, posted.credited_minor);
            assert_eq!(replayed.refund_minor, posted.refund_minor);
            assert_eq!(replayed.refund_id, posted.refund_id);
            let receipt_count: i64 = sqlx::query_scalar(
                "SELECT count(*)::bigint FROM command_receipts WHERE command_id='billtest0502-post-001'",
            )
            .fetch_one(&mut *tx)
            .await
            .unwrap();
            assert_eq!(receipt_count, 1);
            let evidence_count: i64 = sqlx::query_scalar(
                "SELECT count(*)::bigint FROM decision_evidence WHERE command_id='billtest0502-post-001'",
            )
            .fetch_one(&mut *tx)
            .await
            .unwrap();
            assert_eq!(evidence_count, 1);
            assert_eq!(counts_in_tx(&mut tx).await, posted_counts);
            tx.rollback().await.unwrap();
        }
        assert_eq!(baseline_counts(&pool).await, base);
        {
            let mut conn = pool.raw().acquire().await.unwrap();
            let mut tx = conn
                .begin_with("BEGIN ISOLATION LEVEL SERIALIZABLE")
                .await
                .unwrap();
            lock_finance_billing_correction_command_sources(&mut tx)
                .await
                .unwrap();
            let prepared = prepare_billing_correction(
                &mut tx,
                &maker(),
                &write_facts(),
                &CommandKey::new("billtest0306-prep-006").unwrap(),
                "bill-1",
                &correction_input(),
                10,
            )
            .await
            .unwrap();
            assert_eq!(prepared.status, "draft");
            let after_prepare = counts_in_tx(&mut tx).await;
            assert_eq!(after_prepare.0, base.0 + 1);
            assert_eq!(after_prepare.5, base.5 + 1);
            sqlx::query(
                "INSERT INTO money_transaction_snapshots(company_id,source_type,source_id,amount_kind,transaction_date,currency,currency_scale,amount_units,usd_units,fx_rate_id,used_latest_fallback,captured_at) VALUES('co','finance_invoice','inv-1','total','2026-01-15'::date,'THB',2,10000::numeric,10000::numeric,NULL,false,1)",
            )
            .execute(&mut *tx)
            .await
            .unwrap();
            sqlx::query(
                "INSERT INTO company_fx_rates(id,company_id,currency,effective_date,currency_per_usd,confirmed_by,confirmed_at,note) VALUES('fx-billtest0306','co','THB','2026-01-01',36,'maker-1',1,'')",
            )
            .execute(&mut *tx)
            .await
            .unwrap();
            sqlx::raw_sql("SAVEPOINT billing_evidence_guard")
                .execute(&mut *tx)
                .await
                .unwrap();
            let guard_error = sqlx::query(
                "UPDATE finance_billing_corrections SET source_json=(source_json::jsonb||'{\"runs\":\"run-legacy-1\",\"journals\":\"jrn-inv-1\"}'::jsonb)::text WHERE id=$1",
            )
            .bind(&prepared.id)
            .execute(&mut *tx)
            .await
            .err()
            .unwrap();
            let db_error = guard_error.as_database_error().unwrap();
            assert_eq!(db_error.code().as_deref(), Some("23514"));
            assert!(
                db_error
                    .message()
                    .contains("BILLING_CORRECTION_EVIDENCE_IMMUTABLE")
            );
            sqlx::raw_sql("ROLLBACK TO SAVEPOINT billing_evidence_guard")
                .execute(&mut *tx)
                .await
                .unwrap();
            sqlx::raw_sql("RELEASE SAVEPOINT billing_evidence_guard")
                .execute(&mut *tx)
                .await
                .unwrap();
            assert_eq!(counts_in_tx(&mut tx).await, after_prepare);
            let (runs_type, journals_type, runs_len, journals_len, journal_0, journal_1, stored_hash): (
                String,
                String,
                i64,
                i64,
                String,
                String,
                String,
            ) = sqlx::query_as(
                "SELECT jsonb_typeof(source_json::jsonb->'runs'),jsonb_typeof(source_json::jsonb->'journals'),jsonb_array_length(source_json::jsonb->'runs')::bigint,jsonb_array_length(source_json::jsonb->'journals')::bigint,(source_json::jsonb->'journals')->>0,(source_json::jsonb->'journals')->>1,source_hash FROM finance_billing_corrections WHERE id=$1",
            )
            .bind(&prepared.id)
            .fetch_one(&mut *tx)
            .await
            .unwrap();
            assert_eq!(runs_type, "array");
            assert_eq!(journals_type, "array");
            assert_eq!(runs_len, 0);
            assert_eq!(journals_len, 2);
            assert_eq!(journal_0, "jrn-inv-1");
            assert_eq!(journal_1, "jrn-inv-1");
            assert_eq!(stored_hash, prepared.source_hash);
            let posted = post_billing_correction(
                &mut tx,
                &approver(),
                &approve_facts(),
                &CommandKey::new("billtest0306-post-002").unwrap(),
                &prepared.id,
                &BillingCorrectionDecisionInput {
                    expected_version: 1,
                    reason: "Reviewed and approved".to_owned(),
                },
                20,
            )
            .await
            .unwrap();
            assert_eq!(posted.id, prepared.id);
            assert_eq!(posted.status, "posted");
            assert_eq!(posted.version, 2);
            assert_eq!(posted.credited_minor, 6000);
            assert_eq!(posted.refund_minor, 4000);
            assert_eq!(posted.refund_id, Some(format!("refund-{}", prepared.id)));
            let (status, reviewed_by, posted_hash): (String, String, String) =
                sqlx::query_as(
                    "SELECT status,reviewed_by,source_hash FROM finance_billing_corrections WHERE id=$1",
                )
                .bind(&prepared.id)
                .fetch_one(&mut *tx)
                .await
                .unwrap();
            assert_eq!(status, "posted");
            assert_eq!(reviewed_by, "approver-1");
            assert_eq!(posted_hash, prepared.source_hash);
            let counts = counts_in_tx(&mut tx).await;
            assert_eq!(counts.0, base.0 + 1);
            assert_eq!(counts.4, base.4 + 1);
            assert!(counts.1 > after_prepare.1);
            assert!(counts.2 > after_prepare.2);
            assert!(counts.3 > after_prepare.3);
            assert!(counts.5 > after_prepare.5);
            let (receipt_operation, receipt_record_id, receipt_hash, receipt_authority): (
                String,
                String,
                String,
                String,
            ) = sqlx::query_as(
                "SELECT operation,record_id,request_hash,authority_json FROM command_receipts WHERE command_id='billtest0306-post-002'",
            )
            .fetch_one(&mut *tx)
            .await
            .unwrap();
            assert_eq!(receipt_operation, "finance.billing-correction.post");
            assert_eq!(receipt_record_id, prepared.id);
            assert_eq!(receipt_hash.len(), 64);
            let (evidence_record_id, evidence_action, evidence_actor_id, evidence_assignment_id, evidence_version, evidence_digest, evidence_authority): (
                String,
                String,
                String,
                String,
                i64,
                String,
                String,
            ) = sqlx::query_as(
                "SELECT record_id,action,actor_id,assignment_id,reviewed_version,input_digest,authority_json FROM decision_evidence WHERE command_id='billtest0306-post-002'",
            )
            .fetch_one(&mut *tx)
            .await
            .unwrap();
            assert_eq!(evidence_record_id, prepared.id);
            assert_eq!(evidence_action, receipt_operation);
            assert_eq!(evidence_actor_id, "approver-1");
            assert_eq!(evidence_assignment_id, "assign-approver");
            assert_eq!(evidence_version, 1);
            assert_eq!(evidence_digest.len(), 64);
            assert_eq!(evidence_authority, receipt_authority);
            let replayed = post_billing_correction(
                &mut tx,
                &approver(),
                &approve_facts(),
                &CommandKey::new("billtest0306-post-002").unwrap(),
                &prepared.id,
                &BillingCorrectionDecisionInput {
                    expected_version: 1,
                    reason: "Reviewed and approved".to_owned(),
                },
                20,
            )
            .await
            .unwrap();
            assert_eq!(replayed.id, posted.id);
            assert_eq!(replayed.status, posted.status);
            assert_eq!(replayed.version, posted.version);
            assert_eq!(replayed.credit_journal_id, posted.credit_journal_id);
            assert_eq!(replayed.replacement_bill_id, posted.replacement_bill_id);
            assert_eq!(replayed.credited_minor, posted.credited_minor);
            assert_eq!(replayed.refund_minor, posted.refund_minor);
            assert_eq!(replayed.refund_id, posted.refund_id);
            let receipt_count: i64 = sqlx::query_scalar(
                "SELECT count(*)::bigint FROM command_receipts WHERE command_id='billtest0306-post-002'",
            )
            .fetch_one(&mut *tx)
            .await
            .unwrap();
            assert_eq!(receipt_count, 1);
            let evidence_count: i64 = sqlx::query_scalar(
                "SELECT count(*)::bigint FROM decision_evidence WHERE command_id='billtest0306-post-002'",
            )
            .fetch_one(&mut *tx)
            .await
            .unwrap();
            assert_eq!(evidence_count, 1);
            let replay_hash: String = sqlx::query_scalar(
                "SELECT request_hash FROM command_receipts WHERE command_id='billtest0306-post-002'",
            )
            .fetch_one(&mut *tx)
            .await
            .unwrap();
            assert_eq!(replay_hash, receipt_hash);
            let replay_source_hash: String = sqlx::query_scalar(
                "SELECT source_hash FROM finance_billing_corrections WHERE id=$1",
            )
            .bind(&prepared.id)
            .fetch_one(&mut *tx)
            .await
            .unwrap();
            assert_eq!(replay_source_hash, prepared.source_hash);
            assert_eq!(counts_in_tx(&mut tx).await, counts);
            sqlx::query("SET CONSTRAINTS ALL IMMEDIATE")
                .execute(&mut *tx)
                .await
                .unwrap();
            let (credit_journal_id, replacement_bill_id, credit_type, credit_source, credit_status, orig_status, orig_outstanding, orig_base_outstanding, repl_invoice, repl_no_charge): (
                String,
                String,
                String,
                String,
                String,
                String,
                i64,
                i64,
                Option<String>,
                Option<String>,
            ) = sqlx::query_as(
                "SELECT c.credit_journal_id,c.replacement_bill_id,j.source_type,j.source_id,j.status,i.status,i.outstanding_minor,i.base_outstanding_minor,r.invoice_id,r.no_charge_status FROM finance_billing_corrections c JOIN finance_journals j ON j.id=c.credit_journal_id JOIN finance_invoices i ON i.id=c.invoice_id JOIN finance_business_billing_runs r ON r.id=c.replacement_bill_id WHERE c.id=$1",
            )
            .bind(&prepared.id)
            .fetch_one(&mut *tx)
            .await
            .unwrap();
            assert!(!credit_journal_id.is_empty());
            assert!(!replacement_bill_id.is_empty());
            assert_eq!(credit_type, "business_billing_credit");
            assert_eq!(credit_source, prepared.id);
            assert_eq!(credit_status, "posted");
            assert_eq!(orig_status, "paid");
            assert_eq!(orig_outstanding, 0);
            assert_eq!(orig_base_outstanding, 0);
            assert!(repl_invoice.is_some() || repl_no_charge.as_deref() == Some("approved"));
            let credit_control: i64 = sqlx::query_scalar(
                "SELECT COALESCE(SUM(credit_minor-debit_minor),0)::bigint FROM finance_journal_lines WHERE journal_id=$1 AND account_id='acc-rec'",
            )
            .bind(&credit_journal_id)
            .fetch_one(&mut *tx)
            .await
            .unwrap();
            assert_eq!(credit_control, 10000);
            let (refund_direction, refund_amount, refund_base_amount, refund_journal_id): (
                String,
                i64,
                i64,
                String,
            ) = sqlx::query_as(
                "SELECT direction,amount_minor,base_amount_minor,source_credit_journal_id FROM finance_refund_obligations WHERE billing_correction_id=$1",
            )
            .bind(&prepared.id)
            .fetch_one(&mut *tx)
            .await
            .unwrap();
            assert_eq!(refund_direction, "outgoing");
            assert_eq!(refund_amount, 4000);
            assert_eq!(refund_base_amount, 4000);
            assert_eq!(refund_journal_id, credit_journal_id);
            tx.rollback().await.unwrap();
        }
        assert_eq!(baseline_counts(&pool).await, base);
        let evidence_after_rollback: i64 = sqlx::query_scalar(
            "SELECT count(*)::bigint FROM decision_evidence WHERE command_id='billtest0306-post-002'",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(evidence_after_rollback, 0);
    })
    .await;
}

type ContractCounts = (i64, i64, i64, i64, i64);
type ContractSnapshot = (String, String, Option<String>, bool);

const THB_CONTENT: &str = r#"{"chartId":"ch-1","partyId":"cust-1","number":"SERVICE-1","name":"Signed monthly service","currency":"THB","startDate":"2026-09-16","endDate":"2026-10-31","reason":"Signed independent service evidence","cycle":"monthly","pricing":{"kind":"flat","amount":"100.01"},"receivableAccountId":"acc-rec","deferredAccountId":"acc-def","taxBps":0,"dimensions":{},"obligations":[{"key":"support","name":"Support","standalonePrice":"3.00","revenueAccountId":"acc-rev","mode":"monthly","milestones":[]},{"key":"delivery","name":"Delivery","standalonePrice":"1.00","revenueAccountId":"acc-rev","mode":"point","milestones":[]}]}"#;

const USD_CONTENT: &str = r#"{"chartId":"ch-usd","partyId":"cust-usd","number":"SERVICE-USD","name":"Signed monthly service","currency":"USD","startDate":"2026-09-16","endDate":"2026-10-31","reason":"Signed independent service evidence","cycle":"monthly","pricing":{"kind":"flat","amount":"100.01"},"receivableAccountId":"acc-rec-usd","deferredAccountId":"acc-def-usd","taxBps":0,"dimensions":{},"obligations":[{"key":"support","name":"Support","standalonePrice":"3.00","revenueAccountId":"acc-rev-usd","mode":"monthly","milestones":[]},{"key":"delivery","name":"Delivery","standalonePrice":"1.00","revenueAccountId":"acc-rev-usd","mode":"point","milestones":[]}]}"#;

fn contract_maker() -> FinanceBusinessContractCommandActor {
    FinanceBusinessContractCommandActor {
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

fn contract_write_facts() -> FinanceBusinessContractCommandFacts {
    FinanceBusinessContractCommandFacts {
        has_write_permission: true,
        has_approve_permission: false,
        purchased: true,
        enforcement_disabled: false,
    }
}

fn contract_billing_input() -> BusinessBillingInput {
    BusinessBillingInput {
        expected_version: 2,
        month: Some("2026-09".to_owned()),
        invoice_date: "2026-09-16".to_owned(),
        due_date: "2026-09-30".to_owned(),
        usage_units: 0,
        usage_evidence: String::new(),
    }
}

async fn seed_contract(pool: &Pool) {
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
         ('co','company','co','Co',NULL,'co',NULL,'active',1); \
         INSERT INTO finance_company_tools(company_id,tool,enabled,changed_by,reason,updated_at) VALUES \
         ('co','business_contracts',1,'maker-1','seed',0); \
         INSERT INTO finance_parties(id,company_id,kind,code,name,currency,created_at,updated_at) VALUES \
         ('cust-1','co','customer','C1','Customer','THB',0,0), \
         ('cust-usd','co','customer','C2','Customer USD','USD',0,0); \
         INSERT INTO finance_charts(id,company_id,name,base_currency,status,created_by,created_at,updated_at) VALUES \
         ('ch-1','co','Chart','THB','active','maker-1',0,0), \
         ('ch-usd','co','Chart USD','USD','active','maker-1',0,0); \
         INSERT INTO finance_accounts(id,chart_id,company_id,code,name,category,currency,control_kind,status,created_at,updated_at) VALUES \
         ('acc-rec','ch-1','co','110','Receivable','asset','THB','receivable','active',0,0), \
         ('acc-def','ch-1','co','210','Deferred','liability','THB','none','active',0,0), \
         ('acc-rev','ch-1','co','400','Revenue','revenue','THB','none','active',0,0), \
         ('acc-rec-usd','ch-usd','co','110','Receivable','asset','USD','receivable','active',0,0), \
         ('acc-def-usd','ch-usd','co','210','Deferred','liability','USD','none','active',0,0), \
         ('acc-rev-usd','ch-usd','co','400','Revenue','revenue','USD','none','active',0,0);",
    )
    .execute(pool.raw())
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO finance_business_contracts(id,company_id,root_id,number,name,chart_id,party_id,start_date,end_date,edition,version,status,content_json,source_hash,prepared_by,reason,created_at,updated_at) VALUES \
         ('contract-1','co','contract-1','SERVICE-1','Signed monthly service','ch-1','cust-1','2026-09-16','2026-10-31',1,2,'active',$1,'contract-hash','maker-1','Seed reason',0,0)",
    )
    .bind(THB_CONTENT)
    .execute(pool.raw())
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO finance_business_contracts(id,company_id,root_id,number,name,chart_id,party_id,start_date,end_date,edition,version,status,content_json,source_hash,prepared_by,reason,created_at,updated_at) VALUES \
         ('contract-usd','co','contract-usd','SERVICE-USD','Signed monthly service','ch-usd','cust-usd','2026-09-16','2026-10-31',1,2,'active',$1,'contract-hash-usd','maker-1','Seed reason',0,0)",
    )
    .bind(USD_CONTENT)
    .execute(pool.raw())
    .await
    .unwrap();
}

const CONTRACT_COUNTS_SQL: &str = "SELECT (SELECT count(*) FROM finance_invoices),(SELECT count(*) FROM finance_invoice_line_versions),(SELECT count(*) FROM money_transaction_snapshots),(SELECT count(*) FROM finance_business_billing_runs),(SELECT count(*) FROM command_receipts)";

async fn contract_baseline_counts(pool: &Pool) -> ContractCounts {
    sqlx::query_as(CONTRACT_COUNTS_SQL)
        .fetch_one(pool.raw())
        .await
        .unwrap()
}

async fn contract_counts_in_tx(tx: &mut sqlx::Transaction<'_, sqlx::Postgres>) -> ContractCounts {
    sqlx::query_as(CONTRACT_COUNTS_SQL)
        .fetch_one(&mut **tx)
        .await
        .unwrap()
}

async fn contract_run_billing(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    contract_id: &str,
    key: &str,
) -> Result<PreparedBusinessBillingResult, Error> {
    lock_finance_business_contract_command_sources(&mut **tx).await?;
    prepare_business_billing(
        &mut **tx,
        &contract_maker(),
        &contract_write_facts(),
        &CommandKey::new(key).unwrap(),
        contract_id,
        &contract_billing_input(),
        10,
    )
    .await
}

async fn contract_snapshot(tx: &mut sqlx::Transaction<'_, sqlx::Postgres>, invoice_id: &str) -> ContractSnapshot {
    sqlx::query_as(
        "SELECT amount_units::text,usd_units::text,fx_rate_id,used_latest_fallback FROM money_transaction_snapshots WHERE company_id='co' AND source_type='finance_invoice' AND source_id=$1 AND amount_kind='draft:v1'",
    )
    .bind(invoice_id)
    .fetch_one(&mut **tx)
    .await
    .unwrap()
}

fn contract_assert_grew(before: ContractCounts, after: ContractCounts) {
    assert_eq!(after.0, before.0 + 1);
    assert_eq!(after.1, before.1 + 1);
    assert_eq!(after.2, before.2 + 1);
    assert_eq!(after.3, before.3 + 1);
    assert_eq!(after.4, before.4 + 2);
}

#[tokio::test]
async fn business_contract_prepare_nonusd_postgres_legs() {
    fixture::with_database(4, |pool| async move {
        seed_contract(&pool).await;
        let base = contract_baseline_counts(&pool).await;
        {
            let mut conn = pool.raw().acquire().await.unwrap();
            let mut tx = conn
                .begin_with("BEGIN ISOLATION LEVEL SERIALIZABLE")
                .await
                .unwrap();
            sqlx::query(
                "INSERT INTO company_fx_rates(id,company_id,currency,effective_date,currency_per_usd,confirmed_by,confirmed_at,note) VALUES('fx-fxct0525-dated','co','THB','2026-01-01',36,'maker-1',1,'')",
            )
            .execute(&mut *tx)
            .await
            .unwrap();
            let prepared = contract_run_billing(&mut tx, "contract-1", "fxct0525-bill-001")
                .await
                .unwrap();
            assert_eq!(prepared.status, "draft");
            assert_eq!(prepared.result.subtotal, "50.01");
            assert_eq!(prepared.result.tax, "0.00");
            assert_eq!(prepared.result.total, "50.01");
            assert_eq!(
                prepared.invoice_id.as_deref(),
                Some("invoice-fxct0525-bill-001-invoice")
            );
            let snap = contract_snapshot(&mut tx, "invoice-fxct0525-bill-001-invoice").await;
            assert_eq!(
                snap,
                (
                    "5001".to_owned(),
                    "139".to_owned(),
                    Some("fx-fxct0525-dated".to_owned()),
                    false
                )
            );
            let grown = contract_counts_in_tx(&mut tx).await;
            contract_assert_grew(base, grown);
            let replayed = contract_run_billing(&mut tx, "contract-1", "fxct0525-bill-001")
                .await
                .unwrap();
            assert_eq!(replayed.id, prepared.id);
            assert_eq!(replayed.invoice_id, prepared.invoice_id);
            assert_eq!(replayed.source_hash, prepared.source_hash);
            assert_eq!(contract_counts_in_tx(&mut tx).await, grown);
            tx.rollback().await.unwrap();
        }
        assert_eq!(contract_baseline_counts(&pool).await, base);
        {
            let mut conn = pool.raw().acquire().await.unwrap();
            let mut tx = conn
                .begin_with("BEGIN ISOLATION LEVEL SERIALIZABLE")
                .await
                .unwrap();
            sqlx::query(
                "INSERT INTO company_fx_rates(id,company_id,currency,effective_date,currency_per_usd,confirmed_by,confirmed_at,note) VALUES('fx-fxct0525-latest','co','THB','2026-12-01',36,'maker-1',1,'')",
            )
            .execute(&mut *tx)
            .await
            .unwrap();
            let prepared = contract_run_billing(&mut tx, "contract-1", "fxct0525-bill-002")
                .await
                .unwrap();
            assert_eq!(prepared.status, "draft");
            assert_eq!(
                prepared.invoice_id.as_deref(),
                Some("invoice-fxct0525-bill-002-invoice")
            );
            let snap = contract_snapshot(&mut tx, "invoice-fxct0525-bill-002-invoice").await;
            assert_eq!(
                snap,
                (
                    "5001".to_owned(),
                    "139".to_owned(),
                    Some("fx-fxct0525-latest".to_owned()),
                    true
                )
            );
            contract_assert_grew(base, contract_counts_in_tx(&mut tx).await);
            tx.rollback().await.unwrap();
        }
        assert_eq!(contract_baseline_counts(&pool).await, base);
        {
            let mut conn = pool.raw().acquire().await.unwrap();
            let mut tx = conn
                .begin_with("BEGIN ISOLATION LEVEL SERIALIZABLE")
                .await
                .unwrap();
            let failed = contract_run_billing(&mut tx, "contract-1", "fxct0525-bill-003")
                .await
                .unwrap_err();
            assert_eq!(error_code(&failed), "MANUAL_RATE_REQUIRED");
            assert_eq!(contract_counts_in_tx(&mut tx).await, base);
            tx.rollback().await.unwrap();
        }
        assert_eq!(contract_baseline_counts(&pool).await, base);
        {
            let mut conn = pool.raw().acquire().await.unwrap();
            let mut tx = conn
                .begin_with("BEGIN ISOLATION LEVEL SERIALIZABLE")
                .await
                .unwrap();
            let prepared = contract_run_billing(&mut tx, "contract-usd", "fxct0525-bill-004")
                .await
                .unwrap();
            assert_eq!(prepared.status, "draft");
            assert_eq!(
                prepared.invoice_id.as_deref(),
                Some("invoice-fxct0525-bill-004-invoice")
            );
            let snap = contract_snapshot(&mut tx, "invoice-fxct0525-bill-004-invoice").await;
            assert_eq!(
                snap,
                ("5001".to_owned(), "5001".to_owned(), None, false)
            );
            contract_assert_grew(base, contract_counts_in_tx(&mut tx).await);
            tx.rollback().await.unwrap();
        }
        assert_eq!(contract_baseline_counts(&pool).await, base);
    })
    .await;
}
