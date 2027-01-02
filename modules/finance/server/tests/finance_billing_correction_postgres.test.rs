#![allow(dead_code)]
#[path = "support.rs"]
mod fixture;

use erpx_collaboration_server::public::notification_statement::{
    NotificationStatement, finance_refund_notification_statement,
    plan_finance_refund_notification_statement,
};
use erpx_finance_server::public::finance_billing_correction_command::{
    BillingCorrectionDecisionInput, BillingCorrectionInput, BillingRevisionBillingInput,
    FinanceBillingCorrectionCommandActor, FinanceBillingCorrectionCommandFacts,
    PostedBillingCorrectionResult, PreparedBillingCorrectionResult,
    lock_finance_billing_correction_command_sources, post_billing_correction,
    prepare_billing_correction, reject_billing_correction,
};
use erpx_finance_server::public::finance_business_contract_command::{
    BusinessBillingInput, FinanceBusinessContractCommandActor,
    FinanceBusinessContractCommandFacts, PreparedBusinessBillingResult,
    lock_finance_business_contract_command_sources, prepare_business_billing,
};
use erpx_finance_server::public::finance_refund_command::{
    RefundApprovalInput, RefundCommandActor, RefundCommandFacts, RefundCommandPorts, RefundConfirm,
    RefundConfirmationInput, RefundExportInput, RefundExportItemInput, RefundInstructionInput,
    approve_refund_obligation, confirm_refund_instruction, export_refund_instructions,
    lock_finance_refund_command_sources, prepare_refund_instruction,
};
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, MigrationTrack, PgTransactionError, load_migrations, migrate_database,
};
use erpx_platform_shared_server::public::{BusinessError, CommandKey, CompanyId};
use sqlx::Connection;
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::Barrier;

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

fn refund_approver() -> RefundCommandActor {
    RefundCommandActor {
        user_id: "approver-1".to_owned(),
        assignment_id: "assign-approver".to_owned(),
        role: "finance_approver".to_owned(),
        authority: None,
        iam: None,
        holding_id: "acme".to_owned(),
        company_id: "co".to_owned(),
        branch_id: None,
        department_id: None,
    }
}

fn refund_approve_facts() -> RefundCommandFacts {
    RefundCommandFacts {
        has_read_permission: true,
        has_pay_permission: false,
        has_write_permission: false,
        has_approve_permission: true,
        purchased: true,
        strict_purchased: false,
        authority_current: false,
        holding_scoped: false,
        enforcement_disabled: false,
    }
}

async fn exec_notification(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    statement: &NotificationStatement,
) -> sqlx::Result<sqlx::postgres::PgQueryResult> {
    let mut converted = String::with_capacity(statement.sql.len() + 8);
    let mut position = 0usize;
    for ch in statement.sql.chars() {
        if ch == '?' {
            position += 1;
            converted.push('$');
            converted.push_str(&position.to_string());
        } else {
            converted.push(ch);
        }
    }
    let mut query = sqlx::query(sqlx::AssertSqlSafe(converted.as_str()));
    for value in &statement.values {
        query = query.bind(value.as_str().unwrap_or_default().to_owned());
    }
    query.execute(&mut **tx).await
}

async fn assert_notification_sqlstate(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    statement: &NotificationStatement,
    expected: &str,
) {
    sqlx::raw_sql("SAVEPOINT notification_probe")
        .execute(&mut **tx)
        .await
        .unwrap();
    let error = exec_notification(tx, statement).await.unwrap_err();
    assert_eq!(error.as_database_error().unwrap().code().as_deref(), Some(expected));
    sqlx::raw_sql("ROLLBACK TO SAVEPOINT notification_probe; RELEASE SAVEPOINT notification_probe")
        .execute(&mut **tx)
        .await
        .unwrap();
}

async fn assert_refund_deliveries(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    refund: &str,
    version: i64,
    key: &str,
    users: &[&str],
) {
    let rows: Vec<(String, bool)> = sqlx::query_as(
        "SELECT d.user_id,COALESCE(d.company_id='co' AND e.company_id=d.company_id
           AND s.company_id=d.company_id AND s.user_id=d.user_id AND d.id=$3||'-'||d.user_id
           AND e.id='legacy:'||s.id AND s.record_type=e.source_type AND s.record_id=e.source_id
           AND s.record_version=e.source_version AND s.message=e.preview,false)
         FROM inbox_events e JOIN inbox_deliveries d ON d.event_id=e.id
         LEFT JOIN staff_notifications s ON s.id=d.id
         WHERE e.source_type='refund' AND e.source_id=$1 AND e.source_version=$2
         ORDER BY d.user_id",
    )
    .bind(refund)
    .bind(version)
    .bind(key)
    .fetch_all(&mut **tx)
    .await
    .unwrap();
    assert_eq!(rows.len(), users.len());
    for ((user, linked), expected) in rows.iter().zip(users) {
        assert_eq!(user.as_str(), *expected);
        assert!(*linked, "unmatched refund delivery for {user}");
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
    sqlx::raw_sql(
        "INSERT INTO assignments(id,user_id,role,modules_json,company_id,branch_id,valid_from,valid_until,revoked_at,version,scope_kind,scope_node_id) VALUES \
         ('assign-owner','owner-1','holding_owner','[]','co',NULL,0,9999999999999,NULL,1,'holding',NULL), \
         ('assign-manager','manager-1','finance_approver','[]','co',NULL,0,9999999999999,NULL,1,'holding',NULL), \
         ('assign-approver2','approver-2','finance_approver','[]','co',NULL,0,9999999999999,NULL,1,'holding',NULL), \
         ('assign-maker','maker-1','finance_approver','[]','co',NULL,0,9999999999999,NULL,1,'holding',NULL), \
         ('assign-approver','approver-1','finance_approver','[]','co',NULL,0,9999999999999,NULL,1,'holding',NULL), \
         ('assign-treasury','treasury-1','treasury','[]','co',NULL,0,9999999999999,NULL,1,'holding',NULL), \
         ('assign-preparer','preparer-1','finance_preparer','[]','co',NULL,0,9999999999999,NULL,1,'holding',NULL), \
         ('assign-branch','branch-approver','finance_approver','[]','co','br-1',0,9999999999999,NULL,1,'branch','br-1'), \
         ('assign-dept','dept-approver','finance_approver','[]','co',NULL,0,9999999999999,NULL,1,'department','dept-1'), \
         ('assign-revoked','revoked-approver','finance_approver','[]','co',NULL,0,9999999999999,1,1,'holding',NULL), \
         ('assign-expired','expired-approver','finance_approver','[]','co',NULL,0,1,NULL,1,'holding',NULL), \
         ('assign-future','future-approver','finance_approver','[]','co',NULL,9999999999000,9999999999999,NULL,1,'holding',NULL), \
         ('assign-other','other-approver','finance_approver','[]','co2',NULL,0,9999999999999,NULL,1,'holding',NULL);",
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

async fn assert_post_attribution(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    command_id: &str,
    actor: &FinanceBillingCorrectionCommandActor,
) -> (String, String, String) {
    use sqlx::Row;

    let rows = sqlx::query(
        "SELECT r.actor_id AS receipt_actor,r.authority_json::jsonb->>'assignmentId' AS receipt_assignment, \
                a.actor_id AS audit_actor,a.assignment_id AS audit_assignment, \
                a.authority_json::jsonb->>'assignmentId' AS audit_authority_assignment, \
                e.actor_id AS decision_actor,e.assignment_id AS decision_assignment, \
                s.user_id AS assigned_actor,s.company_id AS assigned_company, \
                a.id AS audit_id,e.id AS decision_id,o.id AS outbox_id \
         FROM command_receipts r \
         JOIN audit_events a USING(command_id) \
         JOIN decision_evidence e USING(command_id) \
         JOIN outbox_events o USING(command_id) \
         LEFT JOIN assignments s ON s.id=a.assignment_id \
         WHERE r.command_id=$1",
    )
    .bind(command_id)
    .fetch_all(&mut **tx)
    .await
    .unwrap();
    assert_eq!(rows.len(), 1);
    let row = &rows[0];
    for column in ["receipt_actor", "audit_actor", "decision_actor"] {
        assert_eq!(row.get::<&str, _>(column), actor.user_id.as_str(), "{column}");
    }
    for column in [
        "receipt_assignment",
        "audit_assignment",
        "audit_authority_assignment",
        "decision_assignment",
    ] {
        assert_eq!(row.get::<&str, _>(column), actor.assignment_id.as_str(), "{column}");
    }
    assert_eq!(
        row.get::<Option<&str>, _>("assigned_actor"),
        Some(actor.user_id.as_str())
    );
    assert_eq!(
        row.get::<Option<&str>, _>("assigned_company"),
        Some(actor.company_id.as_str())
    );
    (
        row.get("audit_id"),
        row.get("decision_id"),
        row.get("outbox_id"),
    )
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
            sqlx::raw_sql(
                "INSERT INTO hr_people(id,user_id,company_id,legal_name,country_code,created_by,created_at,updated_at) \
                 VALUES('person-poster','poster-hr','co','Poster','TH','maker-1',1,1); \
                 INSERT INTO iam_members(company_id,user_id,principal_id,person_id,status,login_policy) VALUES \
                 ('co','maker-1','p-maker','person-maker','active','local'), \
                 ('co','maker-alias','p-maker-alt','person-maker','active','local'), \
                 ('co','approver-1','p-poster','person-poster','active','local'), \
                 ('co','poster-alias','p-poster-alt','person-poster','active','local'), \
                 ('co','suspended-approver','p-suspended',NULL,'suspended','local'), \
                 ('co','stale-directory','p-directory',NULL,'active','directory'); \
                 INSERT INTO assignments(id,user_id,role,modules_json,company_id,valid_from,valid_until,version,scope_kind) \
                 SELECT 'recipient-'||u,u,'finance_approver','[]','co',0,9999999999999,1,'holding' \
                 FROM unnest(ARRAY['maker-alias','poster-alias','poster-hr','suspended-approver','stale-directory']) AS candidate(u)",
            )
            .execute(&mut *tx)
            .await
            .unwrap();
            let grants: (i64, i64) = sqlx::query_as(
                "SELECT count(*),count(*) FILTER (WHERE iam_assignment_active(id,20)) \
                 FROM assignments WHERE company_id='co' AND id LIKE 'recipient-%'",
            )
            .fetch_one(&mut *tx)
            .await
            .unwrap();
            assert_eq!(grants, (5, 3));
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
            let refund_id = format!("refund-{}", prepared.id);
            let recipients: Vec<String> = sqlx::query_scalar(
                "SELECT user_id FROM staff_notifications WHERE record_type='refund' AND record_id=$1 ORDER BY user_id",
            )
            .bind(&refund_id)
            .fetch_all(&mut *tx)
            .await
            .unwrap();
            assert_eq!(
                recipients,
                vec![
                    "approver-2".to_owned(),
                    "manager-1".to_owned(),
                    "owner-1".to_owned()
                ]
            );
            let companies: Vec<String> = sqlx::query_scalar(
                "SELECT DISTINCT company_id FROM staff_notifications WHERE record_type='refund' AND record_id=$1 ORDER BY company_id",
            )
            .bind(&refund_id)
            .fetch_all(&mut *tx)
            .await
            .unwrap();
            assert_eq!(companies, vec!["co".to_owned()]);
            let messages: Vec<String> = sqlx::query_scalar(
                "SELECT DISTINCT message FROM staff_notifications WHERE record_type='refund' AND record_id=$1 ORDER BY message",
            )
            .bind(&refund_id)
            .fetch_all(&mut *tx)
            .await
            .unwrap();
            assert_eq!(
                messages,
                vec!["Reviewed billing credit requires independent refund beneficiary approval".to_owned()]
            );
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
            let approval_recipients: Vec<String> = sqlx::query_scalar(
                "SELECT user_id FROM staff_notifications WHERE record_type='refund' AND record_id=$1 AND message='Reviewed billing credit requires independent refund beneficiary approval' ORDER BY user_id",
            )
            .bind(&refund_id)
            .fetch_all(&mut *tx)
            .await
            .unwrap();
            assert_eq!(
                approval_recipients,
                vec![
                    "approver-2".to_owned(),
                    "manager-1".to_owned(),
                    "owner-1".to_owned()
                ]
            );
            lock_finance_refund_command_sources(&mut tx).await.unwrap();
            let (prior_status, prior_approved_by, obligation_version): (
                String,
                Option<String>,
                i64,
            ) = sqlx::query_as(
                "SELECT status,approved_by,version FROM finance_refund_obligations WHERE id=$1",
            )
            .bind(&refund_id)
            .fetch_one(&mut *tx)
            .await
            .unwrap();
            assert_eq!(prior_status, "pending");
            assert_eq!(prior_approved_by, None);
            let approval_input = RefundApprovalInput {
                expected_version: obligation_version,
                reason: "Verified beneficiary".to_owned(),
                beneficiary_name: "Beneficiary".to_owned(),
                beneficiary_account: "123-456".to_owned(),
            };
            let approved = approve_refund_obligation(
                &mut tx,
                &refund_approver(),
                &refund_approve_facts(),
                &CommandKey::new("billtest0502-approve-001").unwrap(),
                &refund_id,
                &approval_input,
                30,
            )
            .await
            .unwrap();
            assert_eq!(approved.id, refund_id);
            assert_eq!(approved.status, "approved");
            assert_eq!(approved.version, obligation_version + 1);
            let approved_replay = approve_refund_obligation(
                &mut tx,
                &refund_approver(),
                &refund_approve_facts(),
                &CommandKey::new("billtest0502-approve-001").unwrap(),
                &refund_id,
                &approval_input,
                30,
            )
            .await
            .unwrap();
            assert_eq!(approved_replay, approved);
            let (approved_status, approved_by): (String, Option<String>) = sqlx::query_as(
                "SELECT status,approved_by FROM finance_refund_obligations WHERE id=$1",
            )
            .bind(&refund_id)
            .fetch_one(&mut *tx)
            .await
            .unwrap();
            assert_eq!(approved_status, "approved");
            assert_eq!(approved_by.as_deref(), Some("approver-1"));
            let prior_completed: i64 = sqlx::query_scalar(
                "SELECT count(*)::bigint FROM staff_notifications WHERE record_type='refund' AND record_id=$1 AND message='Refund bank evidence matched: review the remaining obligation'",
            )
            .bind(&refund_id)
            .fetch_one(&mut *tx)
            .await
            .unwrap();
            assert_eq!(prior_completed, 0);
            let company = CompanyId::new("co").unwrap();
            let completed = finance_refund_notification_statement(
                &mut tx,
                &company,
                &refund_id,
                "billtest0502-complete-001",
                "Refund bank evidence matched: review the remaining obligation",
                "treasury-1",
                "completed",
            )
            .await
            .unwrap();
            let completed_inserted = exec_notification(&mut tx, &completed).await.unwrap();
            assert_eq!(completed_inserted.rows_affected(), 2);
            let completed_recipients: Vec<String> = sqlx::query_scalar(
                "SELECT user_id FROM staff_notifications WHERE record_type='refund' AND record_id=$1 AND message='Refund bank evidence matched: review the remaining obligation' ORDER BY user_id",
            )
            .bind(&refund_id)
            .fetch_all(&mut *tx)
            .await
            .unwrap();
            assert_eq!(
                completed_recipients,
                vec!["approver-1".to_owned(), "maker-1".to_owned()]
            );
            let completed_companies: Vec<String> = sqlx::query_scalar(
                "SELECT DISTINCT company_id FROM staff_notifications WHERE record_type='refund' AND record_id=$1 AND message='Refund bank evidence matched: review the remaining obligation' ORDER BY company_id",
            )
            .bind(&refund_id)
            .fetch_all(&mut *tx)
            .await
            .unwrap();
            assert_eq!(completed_companies, vec!["co".to_owned()]);
            let completed_replay = finance_refund_notification_statement(
                &mut tx,
                &company,
                &refund_id,
                "billtest0502-complete-001",
                "Refund bank evidence matched: review the remaining obligation",
                "treasury-1",
                "completed",
            )
            .await
            .unwrap();
            assert_notification_sqlstate(&mut tx, &completed_replay, "23505").await;
            let completed_after_replay: Vec<String> = sqlx::query_scalar(
                "SELECT user_id FROM staff_notifications WHERE record_type='refund' AND record_id=$1 AND message='Refund bank evidence matched: review the remaining obligation' ORDER BY user_id",
            )
            .bind(&refund_id)
            .fetch_all(&mut *tx)
            .await
            .unwrap();
            assert_eq!(completed_after_replay, completed_recipients);
            let approval_after_completion: Vec<String> = sqlx::query_scalar(
                "SELECT user_id FROM staff_notifications WHERE record_type='refund' AND record_id=$1 AND message='Reviewed billing credit requires independent refund beneficiary approval' ORDER BY user_id",
            )
            .bind(&refund_id)
            .fetch_all(&mut *tx)
            .await
            .unwrap();
            assert_eq!(approval_after_completion, approval_recipients);
            let planner_approval = finance_refund_notification_statement(
                &mut tx,
                &company,
                &refund_id,
                "fcombo1109-plan-approval-001",
                "Reviewed billing credit requires independent refund beneficiary approval",
                "approver-1",
                "approval",
            )
            .await
            .unwrap();
            let planner_approval_inserted =
                exec_notification(&mut tx, &planner_approval).await.unwrap();
            assert_eq!(planner_approval_inserted.rows_affected(), 3);
            let planner_approval_recipients: Vec<String> = sqlx::query_scalar(
                "SELECT DISTINCT user_id FROM staff_notifications WHERE record_type='refund' AND record_id=$1 AND message='Reviewed billing credit requires independent refund beneficiary approval' ORDER BY user_id",
            )
            .bind(&refund_id)
            .fetch_all(&mut *tx)
            .await
            .unwrap();
            assert_eq!(planner_approval_recipients, approval_recipients);
            let planner_approval_total: i64 = sqlx::query_scalar(
                "SELECT count(*)::bigint FROM staff_notifications WHERE record_type='refund' AND record_id=$1 AND message='Reviewed billing credit requires independent refund beneficiary approval'",
            )
            .bind(&refund_id)
            .fetch_one(&mut *tx)
            .await
            .unwrap();
            assert_eq!(planner_approval_total, 6);
            let planner_approval_replay = finance_refund_notification_statement(
                &mut tx,
                &company,
                &refund_id,
                "fcombo1109-plan-approval-001",
                "Reviewed billing credit requires independent refund beneficiary approval",
                "approver-1",
                "approval",
            )
            .await
            .unwrap();
            assert_notification_sqlstate(&mut tx, &planner_approval_replay, "23505").await;
            let planner_approval_after_replay: Vec<String> = sqlx::query_scalar(
                "SELECT DISTINCT user_id FROM staff_notifications WHERE record_type='refund' AND record_id=$1 AND message='Reviewed billing credit requires independent refund beneficiary approval' ORDER BY user_id",
            )
            .bind(&refund_id)
            .fetch_all(&mut *tx)
            .await
            .unwrap();
            assert_eq!(planner_approval_after_replay, approval_recipients);
            let deliveries: Vec<(String, i64)> = sqlx::query_as(
                "SELECT d.user_id,count(*) FROM inbox_deliveries d \
                 JOIN inbox_events e ON e.id=d.event_id AND e.company_id=d.company_id \
                 WHERE d.company_id='co' AND e.source_type='refund' AND e.source_id=$1 \
                 AND e.preview='Reviewed billing credit requires independent refund beneficiary approval' \
                 GROUP BY d.user_id ORDER BY d.user_id",
            )
            .bind(&refund_id)
            .fetch_all(&mut *tx)
            .await
            .unwrap();
            let expected: Vec<_> = approval_recipients
                .iter()
                .map(|id| (id.clone(), 2_i64))
                .collect();
            assert_eq!(deliveries, expected);
            sqlx::raw_sql("SAVEPOINT actor_completed_isolate")
                .execute(&mut *tx)
                .await
                .unwrap();
            let actor_isolate_updated = sqlx::query(
                "UPDATE finance_refund_obligations SET version=version+1 WHERE id=$1",
            )
            .bind(&refund_id)
            .execute(&mut *tx)
            .await
            .unwrap();
            assert_eq!(actor_isolate_updated.rows_affected(), 1);
            let actor_isolated_version: i64 = sqlx::query_scalar(
                "SELECT version FROM finance_refund_obligations WHERE id=$1",
            )
            .bind(&refund_id)
            .fetch_one(&mut *tx)
            .await
            .unwrap();
            assert_eq!(actor_isolated_version, obligation_version + 2);
            let actor_completed = finance_refund_notification_statement(
                &mut tx,
                &company,
                &refund_id,
                "fcombo1109-complete-actor-001",
                "Refund bank evidence matched: review the remaining obligation",
                "maker-1",
                "completed",
            )
            .await
            .unwrap();
            let actor_completed_inserted =
                exec_notification(&mut tx, &actor_completed).await.unwrap();
            assert_eq!(actor_completed_inserted.rows_affected(), 1);
            let actor_completed_recipients: Vec<String> = sqlx::query_scalar(
                "SELECT user_id FROM staff_notifications WHERE id LIKE 'fcombo1109-complete-actor-001-%' ORDER BY user_id",
            )
            .fetch_all(&mut *tx)
            .await
            .unwrap();
            assert_eq!(actor_completed_recipients, vec!["approver-1".to_owned()]);
            let actor_completed_maker: i64 = sqlx::query_scalar(
                "SELECT count(*)::bigint FROM staff_notifications WHERE id='fcombo1109-complete-actor-001-maker-1'",
            )
            .fetch_one(&mut *tx)
            .await
            .unwrap();
            assert_eq!(actor_completed_maker, 0);
            let actor_completed_replay = finance_refund_notification_statement(
                &mut tx,
                &company,
                &refund_id,
                "fcombo1109-complete-actor-001",
                "Refund bank evidence matched: review the remaining obligation",
                "maker-1",
                "completed",
            )
            .await
            .unwrap();
            assert_notification_sqlstate(&mut tx, &actor_completed_replay, "23505").await;
            let actor_completed_after_replay: Vec<String> = sqlx::query_scalar(
                "SELECT user_id FROM staff_notifications WHERE id LIKE 'fcombo1109-complete-actor-001-%' ORDER BY user_id",
            )
            .fetch_all(&mut *tx)
            .await
            .unwrap();
            assert_eq!(actor_completed_after_replay, actor_completed_recipients);
            sqlx::raw_sql("ROLLBACK TO SAVEPOINT actor_completed_isolate")
                .execute(&mut *tx)
                .await
                .unwrap();
            sqlx::raw_sql("RELEASE SAVEPOINT actor_completed_isolate")
                .execute(&mut *tx)
                .await
                .unwrap();
            let actor_restored_version: i64 = sqlx::query_scalar(
                "SELECT version FROM finance_refund_obligations WHERE id=$1",
            )
            .bind(&refund_id)
            .fetch_one(&mut *tx)
            .await
            .unwrap();
            assert_eq!(actor_restored_version, obligation_version + 1);
            let actor_after_rollback: i64 = sqlx::query_scalar(
                "SELECT count(*)::bigint FROM staff_notifications WHERE id LIKE 'fcombo1109-complete-actor-001-%'",
            )
            .fetch_one(&mut *tx)
            .await
            .unwrap();
            assert_eq!(actor_after_rollback, 0);
            let completed_after_isolation: Vec<String> = sqlx::query_scalar(
                "SELECT user_id FROM staff_notifications WHERE record_type='refund' AND record_id=$1 AND message='Refund bank evidence matched: review the remaining obligation' ORDER BY user_id",
            )
            .bind(&refund_id)
            .fetch_all(&mut *tx)
            .await
            .unwrap();
            assert_eq!(completed_after_isolation, completed_recipients);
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
            let post_entry_ids =
                assert_post_attribution(&mut tx, "billtest0306-post-002", &approver()).await;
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
            assert_eq!(
                assert_post_attribution(&mut tx, "billtest0306-post-002", &approver()).await,
                post_entry_ids
            );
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

#[tokio::test]
async fn billing_correction_concurrent_duplicate_prepare_postgres() {
    fixture::with_database(4, |pool| async move {
        seed(&pool).await;
        let base = baseline_counts(&pool).await;
        async fn duplicate_prepare(
            pool: Pool,
            barrier: Arc<Barrier>,
        ) -> Result<PreparedBillingCorrectionResult, Error> {
            let mut conn = pool.raw().acquire().await.unwrap();
            let mut tx = conn
                .begin_with("BEGIN ISOLATION LEVEL SERIALIZABLE")
                .await
                .unwrap();
            lock_finance_billing_correction_command_sources(&mut tx)
                .await
                .unwrap();
            tokio::time::timeout(Duration::from_secs(10), barrier.wait())
                .await
                .unwrap();
            let outcome = prepare_billing_correction(
                &mut tx,
                &maker(),
                &write_facts(),
                &CommandKey::new("billdup21-prep-001").unwrap(),
                "bill-1",
                &correction_input(),
                10,
            )
            .await;
            match outcome {
                Ok(prepared) => match tx.commit().await {
                    Ok(()) => Ok(prepared),
                    Err(error) => Err(error.into()),
                },
                Err(error) => {
                    let _ = tx.rollback().await;
                    Err(error)
                }
            }
        }
        let barrier = Arc::new(Barrier::new(2));
        let first = tokio::spawn(duplicate_prepare(pool.clone(), barrier.clone()));
        let second = duplicate_prepare(pool.clone(), barrier);
        let (first_outcome, second_outcome) =
            tokio::time::timeout(Duration::from_secs(30), async {
                tokio::join!(async { first.await.unwrap() }, second)
            })
            .await
            .expect("concurrent duplicate workers exceeded bound");
        let (winner, loser) = match (first_outcome, second_outcome) {
            (Ok(winner), Err(loser)) => (winner, loser),
            (Err(loser), Ok(winner)) => (winner, loser),
            (Ok(_), Ok(_)) => panic!("concurrent duplicates both succeeded"),
            (Err(first), Err(second)) => panic!(
                "concurrent duplicates both failed: {} {}",
                error_code(&first),
                error_code(&second)
            ),
        };
        assert_eq!(winner.id, "billing-correction-billdup21-prep-001");
        assert_eq!(winner.status, "draft");
        assert_eq!(winner.version, 1);
        assert_eq!(error_code(&loser), "PERSISTENCE");
        let after = baseline_counts(&pool).await;
        assert_eq!(after.0, base.0 + 1);
        assert_eq!(after.1, base.1);
        assert_eq!(after.2, base.2);
        assert_eq!(after.3, base.3);
        assert_eq!(after.4, base.4);
        assert_eq!(after.5, base.5 + 1);
        {
            let mut conn = pool.raw().acquire().await.unwrap();
            let mut tx = conn
                .begin_with("BEGIN ISOLATION LEVEL SERIALIZABLE")
                .await
                .unwrap();
            lock_finance_billing_correction_command_sources(&mut tx)
                .await
                .unwrap();
            let replayed = prepare_billing_correction(
                &mut tx,
                &maker(),
                &write_facts(),
                &CommandKey::new("billdup21-prep-001").unwrap(),
                "bill-1",
                &correction_input(),
                10,
            )
            .await
            .unwrap();
            assert_eq!(replayed.id, winner.id);
            assert_eq!(replayed.status, winner.status);
            assert_eq!(replayed.version, winner.version);
            assert_eq!(replayed.credit_total, winner.credit_total);
            assert_eq!(replayed.source_hash, winner.source_hash);
            assert_eq!(counts_in_tx(&mut tx).await, after);
            tx.rollback().await.unwrap();
        }
        assert_eq!(baseline_counts(&pool).await, after);
    })
    .await;
}

#[tokio::test]
async fn billing_correction_concurrent_duplicate_post_postgres() {
    fixture::with_database(4, |pool| async move {
        seed(&pool).await;
        let base = baseline_counts(&pool).await;
        let prepared_id = {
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
                &CommandKey::new("bpost37-prep-001").unwrap(),
                "bill-1",
                &correction_input(),
                10,
            )
            .await
            .unwrap();
            assert_eq!(prepared.status, "draft");
            assert_eq!(prepared.version, 1);
            sqlx::query(
                "INSERT INTO money_transaction_snapshots(company_id,source_type,source_id,amount_kind,transaction_date,currency,currency_scale,amount_units,usd_units,fx_rate_id,used_latest_fallback,captured_at) VALUES('co','finance_invoice','inv-1','total','2026-01-15'::date,'THB',2,10000::numeric,10000::numeric,NULL,false,1)",
            )
            .execute(&mut *tx)
            .await
            .unwrap();
            sqlx::query(
                "INSERT INTO company_fx_rates(id,company_id,currency,effective_date,currency_per_usd,confirmed_by,confirmed_at,note) VALUES('fx-bpost37-001','co','THB','2026-01-01',36,'maker-1',1,'')",
            )
            .execute(&mut *tx)
            .await
            .unwrap();
            sqlx::query("SET CONSTRAINTS ALL IMMEDIATE")
                .execute(&mut *tx)
                .await
                .unwrap();
            let prepared_id = prepared.id.clone();
            tx.commit().await.unwrap();
            drop(conn);
            prepared_id
        };
        let prepared_counts = baseline_counts(&pool).await;
        assert_eq!(prepared_counts.0, base.0 + 1);
        assert_eq!(prepared_counts.4, base.4);
        assert_eq!(prepared_counts.5, base.5 + 1);
        async fn duplicate_post(
            pool: Pool,
            barrier: Arc<Barrier>,
            correction_id: String,
        ) -> Result<PostedBillingCorrectionResult, Error> {
            let mut conn = pool.raw().acquire().await.unwrap();
            let mut tx = conn
                .begin_with("BEGIN ISOLATION LEVEL SERIALIZABLE")
                .await
                .unwrap();
            lock_finance_billing_correction_command_sources(&mut tx)
                .await
                .unwrap();
            tokio::time::timeout(Duration::from_secs(10), barrier.wait())
                .await
                .unwrap();
            let outcome = post_billing_correction(
                &mut tx,
                &approver(),
                &approve_facts(),
                &CommandKey::new("bpost37-post-001").unwrap(),
                &correction_id,
                &BillingCorrectionDecisionInput {
                    expected_version: 1,
                    reason: "Reviewed and approved".to_owned(),
                },
                20,
            )
            .await;
            match outcome {
                Ok(posted) => match tx.commit().await {
                    Ok(()) => Ok(posted),
                    Err(error) => Err(error.into()),
                },
                Err(error) => {
                    let _ = tx.rollback().await;
                    Err(error)
                }
            }
        }
        let barrier = Arc::new(Barrier::new(2));
        let first = tokio::spawn(duplicate_post(
            pool.clone(),
            barrier.clone(),
            prepared_id.clone(),
        ));
        let second = duplicate_post(pool.clone(), barrier, prepared_id.clone());
        let (first_outcome, second_outcome) =
            tokio::time::timeout(Duration::from_secs(30), async {
                tokio::join!(async { first.await.unwrap() }, second)
            })
            .await
            .expect("concurrent duplicate posters exceeded bound");
        let (winner, loser) = match (first_outcome, second_outcome) {
            (Ok(winner), Err(loser)) => (winner, loser),
            (Err(loser), Ok(winner)) => (winner, loser),
            (Ok(_), Ok(_)) => panic!("concurrent duplicate posts both succeeded"),
            (Err(first), Err(second)) => panic!(
                "concurrent duplicate posts both failed: {} {}",
                error_code(&first),
                error_code(&second)
            ),
        };
        assert_eq!(winner.id, prepared_id);
        assert_eq!(winner.status, "posted");
        assert_eq!(winner.version, 2);
        assert_eq!(winner.credited_minor, 6000);
        assert_eq!(winner.refund_minor, 4000);
        assert_eq!(winner.refund_id, Some(format!("refund-{}", prepared_id)));
        assert_eq!(error_code(&loser), "PERSISTENCE");
        let committed_counts = baseline_counts(&pool).await;
        assert_eq!(committed_counts.0, prepared_counts.0);
        assert!(committed_counts.1 > prepared_counts.1);
        assert!(committed_counts.2 > prepared_counts.2);
        assert!(committed_counts.3 > prepared_counts.3);
        assert_eq!(committed_counts.4, prepared_counts.4 + 1);
        assert!(committed_counts.5 > prepared_counts.5);
        let refund_id = format!("refund-{}", prepared_id);
        let committed_entry_ids = {
            let mut conn = pool.raw().acquire().await.unwrap();
            let mut tx = conn
                .begin_with("BEGIN ISOLATION LEVEL SERIALIZABLE")
                .await
                .unwrap();
            assert_eq!(counts_in_tx(&mut tx).await, committed_counts);
            let receipt_count: i64 = sqlx::query_scalar(
                "SELECT count(*)::bigint FROM command_receipts WHERE command_id='bpost37-post-001'",
            )
            .fetch_one(&mut *tx)
            .await
            .unwrap();
            assert_eq!(receipt_count, 1);
            let evidence_count: i64 = sqlx::query_scalar(
                "SELECT count(*)::bigint FROM decision_evidence WHERE command_id='bpost37-post-001'",
            )
            .fetch_one(&mut *tx)
            .await
            .unwrap();
            assert_eq!(evidence_count, 1);
            let outbox_count: i64 = sqlx::query_scalar(
                "SELECT count(*)::bigint FROM outbox_events WHERE command_id='bpost37-post-001'",
            )
            .fetch_one(&mut *tx)
            .await
            .unwrap();
            assert_eq!(outbox_count, 1);
            let audit_count: i64 = sqlx::query_scalar(
                "SELECT count(*)::bigint FROM audit_events WHERE command_id='bpost37-post-001'",
            )
            .fetch_one(&mut *tx)
            .await
            .unwrap();
            assert_eq!(audit_count, 1);
            let entry_ids =
                assert_post_attribution(&mut tx, "bpost37-post-001", &approver()).await;
            let obligation_count: i64 = sqlx::query_scalar(
                "SELECT count(*)::bigint FROM finance_refund_obligations WHERE billing_correction_id=$1",
            )
            .bind(&prepared_id)
            .fetch_one(&mut *tx)
            .await
            .unwrap();
            assert_eq!(obligation_count, 1);
            let (direction, amount): (String, i64) = sqlx::query_as(
                "SELECT direction,amount_minor FROM finance_refund_obligations WHERE billing_correction_id=$1",
            )
            .bind(&prepared_id)
            .fetch_one(&mut *tx)
            .await
            .unwrap();
            assert_eq!(direction, "outgoing");
            assert_eq!(amount, 4000);
            let recipients: Vec<String> = sqlx::query_scalar(
                "SELECT user_id FROM staff_notifications WHERE record_type='refund' AND record_id=$1 ORDER BY user_id",
            )
            .bind(&refund_id)
            .fetch_all(&mut *tx)
            .await
            .unwrap();
            assert_eq!(
                recipients,
                vec![
                    "approver-2".to_owned(),
                    "manager-1".to_owned(),
                    "owner-1".to_owned()
                ]
            );
            assert_refund_deliveries(
                &mut tx,
                &refund_id,
                1,
                "bpost37-post-001",
                &["approver-2", "manager-1", "owner-1"],
            )
            .await;
            tx.rollback().await.unwrap();
            drop(conn);
            entry_ids
        };
        {
            let mut conn = pool.raw().acquire().await.unwrap();
            let mut tx = conn
                .begin_with("BEGIN ISOLATION LEVEL SERIALIZABLE")
                .await
                .unwrap();
            lock_finance_billing_correction_command_sources(&mut tx)
                .await
                .unwrap();
            let replayed = post_billing_correction(
                &mut tx,
                &approver(),
                &approve_facts(),
                &CommandKey::new("bpost37-post-001").unwrap(),
                &prepared_id,
                &BillingCorrectionDecisionInput {
                    expected_version: 1,
                    reason: "Reviewed and approved".to_owned(),
                },
                20,
            )
            .await
            .unwrap();
            assert_eq!(replayed.id, winner.id);
            assert_eq!(replayed.status, winner.status);
            assert_eq!(replayed.version, winner.version);
            assert_eq!(replayed.credit_journal_id, winner.credit_journal_id);
            assert_eq!(replayed.replacement_bill_id, winner.replacement_bill_id);
            assert_eq!(replayed.credited_minor, winner.credited_minor);
            assert_eq!(replayed.refund_minor, winner.refund_minor);
            assert_eq!(replayed.refund_id, winner.refund_id);
            assert_eq!(counts_in_tx(&mut tx).await, committed_counts);
            assert_eq!(
                assert_post_attribution(&mut tx, "bpost37-post-001", &approver()).await,
                committed_entry_ids
            );
            assert_refund_deliveries(
                &mut tx,
                &refund_id,
                1,
                "bpost37-post-001",
                &["approver-2", "manager-1", "owner-1"],
            )
            .await;
            sqlx::query("SET CONSTRAINTS ALL IMMEDIATE")
                .execute(&mut *tx)
                .await
                .unwrap();
            tx.commit().await.unwrap();
            drop(conn);
        }
        assert_eq!(baseline_counts(&pool).await, committed_counts);
        {
            let mut conn = pool.raw().acquire().await.unwrap();
            let mut tx = conn
                .begin_with("BEGIN ISOLATION LEVEL SERIALIZABLE")
                .await
                .unwrap();
            assert_eq!(
                assert_post_attribution(&mut tx, "bpost37-post-001", &approver()).await,
                committed_entry_ids
            );
            assert_eq!(counts_in_tx(&mut tx).await, committed_counts);
            assert_refund_deliveries(
                &mut tx,
                &refund_id,
                1,
                "bpost37-post-001",
                &["approver-2", "manager-1", "owner-1"],
            )
            .await;
            tx.rollback().await.unwrap();
        }
        assert_eq!(baseline_counts(&pool).await, committed_counts);
    })
    .await;
}

#[tokio::test]
async fn billing_refund_dual_assignment_postgres_legs() {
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
            sqlx::raw_sql(
                "INSERT INTO assignments(id,user_id,role,modules_json,company_id,branch_id,valid_from,valid_until,revoked_at,version,scope_kind,scope_node_id) VALUES \
                 ('assign-manager-dual','manager-1','holding_owner','[]','co',NULL,0,9999999999999,NULL,1,'holding',NULL), \
                 ('assign-manager-co2','manager-1','finance_approver','[]','co2',NULL,0,9999999999999,NULL,1,'holding',NULL), \
                 ('assign-owner-dual','owner-1','finance_approver','[]','co',NULL,0,9999999999999,NULL,1,'holding',NULL);",
            )
            .execute(&mut *tx)
            .await
            .unwrap();
            let manager_co_assignments: i64 = sqlx::query_scalar(
                "SELECT count(*)::bigint FROM assignments WHERE user_id=$1 AND company_id=$2",
            )
            .bind("manager-1")
            .bind("co")
            .fetch_one(&mut *tx)
            .await
            .unwrap();
            assert_eq!(manager_co_assignments, 2);
            let owner_co_assignments: i64 = sqlx::query_scalar(
                "SELECT count(*)::bigint FROM assignments WHERE user_id=$1 AND company_id=$2",
            )
            .bind("owner-1")
            .bind("co")
            .fetch_one(&mut *tx)
            .await
            .unwrap();
            assert_eq!(owner_co_assignments, 2);
            let prepared = prepare_billing_correction(
                &mut tx,
                &maker(),
                &write_facts(),
                &CommandKey::new("nrecv23-prep-001").unwrap(),
                "bill-1",
                &correction_input(),
                10,
            )
            .await
            .unwrap();
            assert_eq!(prepared.status, "draft");
            assert_eq!(prepared.version, 1);
            assert_eq!(prepared.credit_total, "100.00");
            sqlx::query(
                "INSERT INTO money_transaction_snapshots(company_id,source_type,source_id,amount_kind,transaction_date,currency,currency_scale,amount_units,usd_units,fx_rate_id,used_latest_fallback,captured_at) VALUES('co','finance_invoice','inv-1','total','2026-01-15'::date,'THB',2,10000::numeric,10000::numeric,NULL,false,1)",
            )
            .execute(&mut *tx)
            .await
            .unwrap();
            sqlx::query(
                "INSERT INTO company_fx_rates(id,company_id,currency,effective_date,currency_per_usd,confirmed_by,confirmed_at,note) VALUES('fx-nrecv23-001','co','THB','2026-01-01',36,'maker-1',1,'')",
            )
            .execute(&mut *tx)
            .await
            .unwrap();
            let posted = post_billing_correction(
                &mut tx,
                &approver(),
                &approve_facts(),
                &CommandKey::new("nrecv23-post-001").unwrap(),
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
            let refund_id = format!("refund-{}", prepared.id);
            let recipients: Vec<String> = sqlx::query_scalar(
                "SELECT user_id FROM staff_notifications WHERE record_type='refund' AND record_id=$1 ORDER BY user_id",
            )
            .bind(&refund_id)
            .fetch_all(&mut *tx)
            .await
            .unwrap();
            assert_eq!(
                recipients,
                vec![
                    "approver-2".to_owned(),
                    "manager-1".to_owned(),
                    "owner-1".to_owned()
                ]
            );
            let companies: Vec<String> = sqlx::query_scalar(
                "SELECT DISTINCT company_id FROM staff_notifications WHERE record_type='refund' AND record_id=$1 ORDER BY company_id",
            )
            .bind(&refund_id)
            .fetch_all(&mut *tx)
            .await
            .unwrap();
            assert_eq!(companies, vec!["co".to_owned()]);
            let manager_notifications: i64 = sqlx::query_scalar(
                "SELECT count(*)::bigint FROM staff_notifications WHERE record_type='refund' AND record_id=$1 AND user_id=$2",
            )
            .bind(&refund_id)
            .bind("manager-1")
            .fetch_one(&mut *tx)
            .await
            .unwrap();
            assert_eq!(manager_notifications, 1);
            let other_notifications: i64 = sqlx::query_scalar(
                "SELECT count(*)::bigint FROM staff_notifications WHERE record_type='refund' AND record_id=$1 AND user_id=$2",
            )
            .bind(&refund_id)
            .bind("other-approver")
            .fetch_one(&mut *tx)
            .await
            .unwrap();
            assert_eq!(other_notifications, 0);
            let posted_counts = counts_in_tx(&mut tx).await;
            assert_eq!(posted_counts.4, base.4 + 1);
            let replayed = post_billing_correction(
                &mut tx,
                &approver(),
                &approve_facts(),
                &CommandKey::new("nrecv23-post-001").unwrap(),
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
            assert_eq!(counts_in_tx(&mut tx).await, posted_counts);
            let approval_recipients: Vec<String> = sqlx::query_scalar(
                "SELECT user_id FROM staff_notifications WHERE record_type='refund' AND record_id=$1 AND message='Reviewed billing credit requires independent refund beneficiary approval' ORDER BY user_id",
            )
            .bind(&refund_id)
            .fetch_all(&mut *tx)
            .await
            .unwrap();
            assert_eq!(
                approval_recipients,
                vec![
                    "approver-2".to_owned(),
                    "manager-1".to_owned(),
                    "owner-1".to_owned()
                ]
            );
            let manager_after_replay: i64 = sqlx::query_scalar(
                "SELECT count(*)::bigint FROM staff_notifications WHERE record_type='refund' AND record_id=$1 AND user_id=$2",
            )
            .bind(&refund_id)
            .bind("manager-1")
            .fetch_one(&mut *tx)
            .await
            .unwrap();
            assert_eq!(manager_after_replay, 1);
            let company = CompanyId::new("co").unwrap();
            let other_company = CompanyId::new("co2").unwrap();
            let other_company_error = finance_refund_notification_statement(
                &mut tx,
                &other_company,
                &refund_id,
                "nrecv23-xcompany-001",
                "Reviewed billing credit requires independent refund beneficiary approval",
                "approver-1",
                "approval",
            )
            .await
            .unwrap_err();
            assert_eq!(error_code(&other_company_error), "NOTIFICATION_STATEMENT_INVALID");
            let planner_other_company = plan_finance_refund_notification_statement(
                &other_company,
                &refund_id,
                "nrecv23-plan-xcompany-001",
                "Reviewed billing credit requires independent refund beneficiary approval",
                "approver-1",
                "approval",
            )
            .unwrap();
            assert_notification_sqlstate(&mut tx, &planner_other_company, "22012").await;
            let other_company_planner_rows: i64 = sqlx::query_scalar(
                "SELECT count(*)::bigint FROM staff_notifications WHERE id LIKE 'nrecv23-plan-xcompany-001-%'",
            )
            .fetch_one(&mut *tx)
            .await
            .unwrap();
            assert_eq!(other_company_planner_rows, 0);
            let planner_approval = finance_refund_notification_statement(
                &mut tx,
                &company,
                &refund_id,
                "nrecv23-plan-approval-001",
                "Reviewed billing credit requires independent refund beneficiary approval",
                "approver-1",
                "approval",
            )
            .await
            .unwrap();
            assert_notification_sqlstate(&mut tx, &planner_approval, "23505").await;
            assert_refund_deliveries(
                &mut tx, &refund_id, 1, "nrecv23-post-001", &["approver-2", "manager-1", "owner-1"],
            )
            .await;
            lock_finance_refund_command_sources(&mut tx).await.unwrap();
            let manager = RefundCommandActor {
                user_id: "manager-1".to_owned(),
                assignment_id: "assign-manager".to_owned(),
                ..refund_approver()
            };
            let approval = RefundApprovalInput {
                expected_version: 1,
                reason: "Verified beneficiary".to_owned(),
                beneficiary_name: "Beneficiary".to_owned(),
                beneficiary_account: "123-456".to_owned(),
            };
            let approval_key = CommandKey::new("dual-refund-approve-001").unwrap();
            let approved = approve_refund_obligation(
                &mut tx, &manager, &refund_approve_facts(), &approval_key, &refund_id, &approval, 30,
            )
            .await
            .unwrap();
            assert_eq!(approved.status, "approved");
            assert_eq!(approved.version, 2);
            let completion_key = "dual-refund-completed-001";
            let completion = finance_refund_notification_statement(
                &mut tx,
                &company,
                &refund_id,
                completion_key,
                "Refund bank evidence matched: review the remaining obligation",
                "treasury-1",
                "completed",
            )
            .await
            .unwrap();
            let inserted = exec_notification(&mut tx, &completion).await.unwrap();
            assert_eq!(inserted.rows_affected(), 2);
            let completed_users = ["maker-1", "manager-1"];
            assert_refund_deliveries(
                &mut tx, &refund_id, approved.version, completion_key, &completed_users,
            )
            .await;
            assert_notification_sqlstate(&mut tx, &completion, "23505").await;
            let replay = approve_refund_obligation(
                &mut tx, &manager, &refund_approve_facts(), &approval_key, &refund_id, &approval, 31,
            )
            .await
            .unwrap();
            assert_eq!(replay, approved);
            assert_refund_deliveries(
                &mut tx, &refund_id, approved.version, completion_key, &completed_users,
            )
            .await;
            assert_refund_deliveries(
                &mut tx, &refund_id, 1, "nrecv23-post-001", &["approver-2", "manager-1", "owner-1"],
            )
            .await;
            let approval_total_after_replay: i64 = sqlx::query_scalar(
                "SELECT count(*)::bigint FROM staff_notifications WHERE record_type='refund' AND record_id=$1 AND message='Reviewed billing credit requires independent refund beneficiary approval'",
            )
            .bind(&refund_id)
            .fetch_one(&mut *tx)
            .await
            .unwrap();
            assert_eq!(approval_total_after_replay, 3);
            sqlx::raw_sql("SAVEPOINT nrecv23_zero_eligible")
                .execute(&mut *tx)
                .await
                .unwrap();
            sqlx::query("UPDATE assignments SET revoked_at=1 WHERE company_id='co'")
                .execute(&mut *tx)
                .await
                .unwrap();
            let zero_eligible_plan = finance_refund_notification_statement(
                &mut tx,
                &company,
                &refund_id,
                "nrecv23-zero-eligible-001",
                "Reviewed billing credit requires independent refund beneficiary approval",
                "approver-1",
                "approval",
            )
            .await
            .unwrap();
            let zero_eligible_inserted = exec_notification(&mut tx, &zero_eligible_plan)
                .await
                .unwrap();
            assert_eq!(zero_eligible_inserted.rows_affected(), 0);
            let zero_eligible_rows: i64 = sqlx::query_scalar(
                "SELECT count(*)::bigint FROM staff_notifications WHERE id LIKE 'nrecv23-zero-eligible-001-%'",
            )
            .fetch_one(&mut *tx)
            .await
            .unwrap();
            assert_eq!(zero_eligible_rows, 0);
            sqlx::raw_sql("ROLLBACK TO SAVEPOINT nrecv23_zero_eligible")
                .execute(&mut *tx)
                .await
                .unwrap();
            sqlx::raw_sql("RELEASE SAVEPOINT nrecv23_zero_eligible")
                .execute(&mut *tx)
                .await
                .unwrap();
            let approval_total_after_zero: i64 = sqlx::query_scalar(
                "SELECT count(*)::bigint FROM staff_notifications WHERE record_type='refund' AND record_id=$1 AND message='Reviewed billing credit requires independent refund beneficiary approval'",
            )
            .bind(&refund_id)
            .fetch_one(&mut *tx)
            .await
            .unwrap();
            assert_eq!(approval_total_after_zero, 3);
            tx.rollback().await.unwrap();
        }
        assert_eq!(baseline_counts(&pool).await, base);
    })
    .await;
}

#[tokio::test]
async fn billing_post_committed_replay_postgres_legs() {
    fixture::with_database(4, |pool| async move {
        seed(&pool).await;
        let base = baseline_counts(&pool).await;
        let mut conn1 = pool.raw().acquire().await.unwrap();
        let mut tx = conn1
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
            &CommandKey::new("acommit21-prep-001").unwrap(),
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
            "INSERT INTO company_fx_rates(id,company_id,currency,effective_date,currency_per_usd,confirmed_by,confirmed_at,note) VALUES('fx-acommit21','co','THB','2026-01-01',36,'maker-1',1,'')",
        )
        .execute(&mut *tx)
        .await
        .unwrap();
        let posted = post_billing_correction(
            &mut tx,
            &approver(),
            &approve_facts(),
            &CommandKey::new("acommit21-post-001").unwrap(),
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
        let committed_counts = counts_in_tx(&mut tx).await;
        assert_eq!(committed_counts.0, base.0 + 1);
        assert_eq!(committed_counts.4, base.4 + 1);
        assert!(committed_counts.1 > after_prepare.1);
        assert!(committed_counts.2 > after_prepare.2);
        assert!(committed_counts.3 > after_prepare.3);
        assert!(committed_counts.5 > after_prepare.5);
        let receipt_count: i64 = sqlx::query_scalar(
            "SELECT count(*)::bigint FROM command_receipts WHERE command_id='acommit21-post-001'",
        )
        .fetch_one(&mut *tx)
        .await
        .unwrap();
        assert_eq!(receipt_count, 1);
        let evidence_count: i64 = sqlx::query_scalar(
            "SELECT count(*)::bigint FROM decision_evidence WHERE command_id='acommit21-post-001'",
        )
        .fetch_one(&mut *tx)
        .await
        .unwrap();
        assert_eq!(evidence_count, 1);
        let outbox_count: i64 = sqlx::query_scalar(
            "SELECT count(*)::bigint FROM outbox_events WHERE command_id='acommit21-post-001'",
        )
        .fetch_one(&mut *tx)
        .await
        .unwrap();
        assert_eq!(outbox_count, 1);
        let committed_entry_ids =
            assert_post_attribution(&mut tx, "acommit21-post-001", &approver()).await;
        let refund_id = format!("refund-{}", prepared.id);
        let committed_recipients: Vec<String> = sqlx::query_scalar(
            "SELECT user_id FROM staff_notifications WHERE record_type='refund' AND record_id=$1 ORDER BY user_id",
        )
        .bind(&refund_id)
        .fetch_all(&mut *tx)
        .await
        .unwrap();
        assert_eq!(
            committed_recipients,
            vec![
                "approver-2".to_owned(),
                "manager-1".to_owned(),
                "owner-1".to_owned()
            ]
        );
        assert_refund_deliveries(
            &mut tx, &refund_id, 1, "acommit21-post-001", &["approver-2", "manager-1", "owner-1"],
        )
        .await;
        sqlx::query("SET CONSTRAINTS ALL IMMEDIATE")
            .execute(&mut *tx)
            .await
            .unwrap();
        tx.commit().await.unwrap();
        drop(conn1);
        assert_eq!(baseline_counts(&pool).await, committed_counts);
        let pool_recipients: Vec<String> = sqlx::query_scalar(
            "SELECT user_id FROM staff_notifications WHERE record_type='refund' AND record_id=$1 ORDER BY user_id",
        )
        .bind(&refund_id)
        .fetch_all(pool.raw())
        .await
        .unwrap();
        assert_eq!(pool_recipients, committed_recipients);
        let mut conn2 = pool.raw().acquire().await.unwrap();
        let mut tx = conn2
            .begin_with("BEGIN ISOLATION LEVEL SERIALIZABLE")
            .await
            .unwrap();
        lock_finance_billing_correction_command_sources(&mut tx)
            .await
            .unwrap();
        let replayed = post_billing_correction(
            &mut tx,
            &approver(),
            &approve_facts(),
            &CommandKey::new("acommit21-post-001").unwrap(),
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
        assert_eq!(counts_in_tx(&mut tx).await, committed_counts);
        let receipt_count: i64 = sqlx::query_scalar(
            "SELECT count(*)::bigint FROM command_receipts WHERE command_id='acommit21-post-001'",
        )
        .fetch_one(&mut *tx)
        .await
        .unwrap();
        assert_eq!(receipt_count, 1);
        let evidence_count: i64 = sqlx::query_scalar(
            "SELECT count(*)::bigint FROM decision_evidence WHERE command_id='acommit21-post-001'",
        )
        .fetch_one(&mut *tx)
        .await
        .unwrap();
        assert_eq!(evidence_count, 1);
        let outbox_count: i64 = sqlx::query_scalar(
            "SELECT count(*)::bigint FROM outbox_events WHERE command_id='acommit21-post-001'",
        )
        .fetch_one(&mut *tx)
        .await
        .unwrap();
        assert_eq!(outbox_count, 1);
        let replay_recipients: Vec<String> = sqlx::query_scalar(
            "SELECT user_id FROM staff_notifications WHERE record_type='refund' AND record_id=$1 ORDER BY user_id",
        )
        .bind(&refund_id)
        .fetch_all(&mut *tx)
        .await
        .unwrap();
        assert_eq!(replay_recipients, committed_recipients);
        assert_refund_deliveries(
            &mut tx, &refund_id, 1, "acommit21-post-001", &["approver-2", "manager-1", "owner-1"],
        )
        .await;
        assert_eq!(
            assert_post_attribution(&mut tx, "acommit21-post-001", &approver()).await,
            committed_entry_ids
        );
        sqlx::query("SET CONSTRAINTS ALL IMMEDIATE")
            .execute(&mut *tx)
            .await
            .unwrap();
        tx.commit().await.unwrap();
        drop(conn2);
        assert_eq!(baseline_counts(&pool).await, committed_counts);
        let mut conn3 = pool.raw().acquire().await.unwrap();
        let mut tx = conn3
            .begin_with("BEGIN ISOLATION LEVEL SERIALIZABLE")
            .await
            .unwrap();
        assert_eq!(
            assert_post_attribution(&mut tx, "acommit21-post-001", &approver()).await,
            committed_entry_ids
        );
        assert_eq!(counts_in_tx(&mut tx).await, committed_counts);
        assert_refund_deliveries(
            &mut tx, &refund_id, 1, "acommit21-post-001", &["approver-2", "manager-1", "owner-1"],
        )
        .await;
        tx.rollback().await.unwrap();
        drop(conn3);
        assert_eq!(baseline_counts(&pool).await, committed_counts);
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

async fn users_for(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    refund_id: &str,
    message: &str,
) -> Vec<String> {
    sqlx::query_scalar(
        "SELECT user_id FROM staff_notifications WHERE record_type='refund' AND record_id=$1 AND message=$2 ORDER BY user_id",
    )
    .bind(refund_id)
    .bind(message)
    .fetch_all(&mut **tx)
    .await
    .unwrap()
}

async fn rows_for(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    company: &CompanyId,
    refund_id: &str,
    key: &str,
    message: &str,
    actor: &str,
    audience: &str,
) -> u64 {
    let planned = finance_refund_notification_statement(
        &mut **tx,
        company,
        refund_id,
        key,
        message,
        actor,
        audience,
    )
    .await
    .unwrap();
    exec_notification(tx, &planned).await.unwrap().rows_affected()
}

#[tokio::test]
async fn refund_treasury_review_standalone_postgres_noop() {
    fixture::with_database(4, |pool| async move {
        seed(&pool).await;
        let base = baseline_counts(&pool).await;
        let treasury_message = "Refund approved: prepare and verify bank instructions";
        let review_message = "Refund bank exception updated: review source evidence before retrying";
        let approval_message = "Reviewed billing credit requires independent refund beneficiary approval";
        let completed_message = "Refund bank evidence matched: review the remaining obligation";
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
            &CommandKey::new("fneg1104-prepare-001").unwrap(),
            "bill-1",
            &correction_input(),
            10,
        )
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO money_transaction_snapshots(company_id,source_type,source_id,amount_kind,transaction_date,currency,currency_scale,amount_units,usd_units,fx_rate_id,used_latest_fallback,captured_at) VALUES('co','finance_invoice','inv-1','total','2026-01-15'::date,'THB',2,10000::numeric,10000::numeric,NULL,false,1)",
        )
        .execute(&mut *tx)
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO company_fx_rates(id,company_id,currency,effective_date,currency_per_usd,confirmed_by,confirmed_at,note) VALUES('fx-fneg1104','co','THB','2026-01-01',36,'maker-1',1,'')",
        )
        .execute(&mut *tx)
        .await
        .unwrap();
        let posted = post_billing_correction(
            &mut tx,
            &approver(),
            &approve_facts(),
            &CommandKey::new("fneg1104-post-001").unwrap(),
            &prepared.id,
            &BillingCorrectionDecisionInput {
                expected_version: 1,
                reason: "Reviewed and approved".to_owned(),
            },
            20,
        )
        .await
        .unwrap();
        let refund_id = posted.refund_id.clone().unwrap();
        let obligation_version: i64 = sqlx::query_scalar(
            "SELECT version FROM finance_refund_obligations WHERE id=$1",
        )
        .bind(&refund_id)
        .fetch_one(&mut *tx)
        .await
        .unwrap();
        lock_finance_refund_command_sources(&mut tx).await.unwrap();
        let approved = approve_refund_obligation(
            &mut tx,
            &refund_approver(),
            &refund_approve_facts(),
            &CommandKey::new("fneg1104-approve-001").unwrap(),
            &refund_id,
            &RefundApprovalInput {
                expected_version: obligation_version,
                reason: "Verified beneficiary".to_owned(),
                beneficiary_name: "Beneficiary".to_owned(),
                beneficiary_account: "123-456".to_owned(),
            },
            30,
        )
        .await
        .unwrap();
        assert_eq!(approved.status, "approved");
        let approved_by: Option<String> = sqlx::query_scalar(
            "SELECT approved_by FROM finance_refund_obligations WHERE id=$1",
        )
        .bind(&refund_id)
        .fetch_one(&mut *tx)
        .await
        .unwrap();
        assert_eq!(approved_by.as_deref(), Some("approver-1"));
        let company = CompanyId::new("co").unwrap();
        assert_eq!(users_for(&mut tx, &refund_id, treasury_message).await, Vec::<String>::new());
        assert_eq!(users_for(&mut tx, &refund_id, review_message).await, Vec::<String>::new());
        let prior_total: i64 = sqlx::query_scalar(
            "SELECT count(*)::bigint FROM staff_notifications WHERE record_type='refund' AND record_id=$1",
        )
        .bind(&refund_id)
        .fetch_one(&mut *tx)
        .await
        .unwrap();
        assert_eq!(
            rows_for(
                &mut tx,
                &company,
                &refund_id,
                "fneg1104-standalone-treasury-001",
                treasury_message,
                "approver-1",
                "treasury",
            )
            .await,
            0
        );
        assert_eq!(users_for(&mut tx, &refund_id, treasury_message).await, Vec::<String>::new());
        assert_eq!(
            rows_for(
                &mut tx,
                &company,
                &refund_id,
                "fneg1104-standalone-review-001",
                review_message,
                "approver-1",
                "review",
            )
            .await,
            0
        );
        assert_eq!(users_for(&mut tx, &refund_id, review_message).await, Vec::<String>::new());
        let after_total: i64 = sqlx::query_scalar(
            "SELECT count(*)::bigint FROM staff_notifications WHERE record_type='refund' AND record_id=$1",
        )
        .bind(&refund_id)
        .fetch_one(&mut *tx)
        .await
        .unwrap();
        assert_eq!(after_total, prior_total);
        sqlx::query(
            "INSERT INTO organization_nodes(id,kind,slug,display_name,parent_id,company_id,branch_id,status,hierarchy_revision) VALUES ('br','branch','br','Br','co','co',NULL,'active',1)",
        )
        .execute(&mut *tx)
        .await
        .unwrap();
        sqlx::raw_sql(
            "INSERT INTO finance_business_billing_runs(id,company_id,contract_id,root_id,contract_version,billing_key,service_from,service_to,input_json,result_json,source_hash,invoice_id,invoice_version,created_by,created_at,no_charge_status,parent_run_id,parent_version,bill_edition,contract_content_json,revision_reason) VALUES \
             ('bill-neg-2','co','contract-1','contract-1',3,'once-neg-2','2026-01-01','2026-12-31','{\"invoiceDate\":\"2026-01-15\",\"dueDate\":\"2026-01-31\",\"usageUnits\":0,\"usageEvidence\":\"\"}','{\"subtotal\":\"100.00\",\"tax\":\"0.00\"}','bill-neg-hash','inv-1',2,'maker-1',1,NULL,NULL,NULL,1,NULL,NULL); \
             INSERT INTO finance_billing_corrections(id,company_id,billing_run_id,invoice_id,number,entry_date,period_id,input_json,result_json,source_hash,source_json,subtotal_minor,tax_minor,total_minor,credited_minor,refund_minor,status,prepared_by,reason,created_at,updated_at) VALUES \
             ('corr-neg-mislink','co2','bill-neg-2','inv-1','BC-NEG-MISLINK','2026-06-15','per-1','{}','{}','corr-neg-mislink-hash','{}',10000,0,10000,0,10000,'draft','maker-1','Mislinked source fixture',1,1); \
             INSERT INTO finance_parties(id,company_id,kind,code,name,currency,created_at,updated_at) VALUES \
             ('cust-neg-2','co2','customer','C-NEG-2','Other customer','THB',0,0); \
             INSERT INTO finance_invoices(id,company_id,party_id,kind,invoice_number,invoice_date,due_date,currency,subtotal_minor,tax_minor,total_minor,outstanding_minor,debit_account_id,credit_account_id,created_by,created_at,updated_at) VALUES \
             ('inv-neg-2','co2','cust-neg-2','receivable','INV-NEG-2','2026-11-01','2026-11-10','THB',100,0,100,100,'acc-rec','acc-def','maker-1',1,1); \
             INSERT INTO commerce_warehouses(id,company_id,branch_id,code,name,status,version) VALUES \
             ('wh-neg-1','co','br','W-NEG-1','Warehouse','active',1), \
             ('wh-neg-2','co2','br','W-NEG-2','Warehouse','active',1); \
             INSERT INTO commerce_orders(id,company_id,branch_id,department_id,kind,number,party_id,warehouse_id,currency,order_date,due_date,subtotal_minor,tax_minor,created_by,created_at,updated_at) VALUES \
             ('ord-neg-1','co','br',NULL,'sales','S-NEG-1','cust-1','wh-neg-1','THB','2026-11-01','2026-11-10',100,0,'maker-1',1,1), \
             ('ord-neg-2','co2','br',NULL,'sales','S-NEG-2','cust-neg-2','wh-neg-2','THB','2026-11-01','2026-11-10',100,0,'maker-1',1,1); \
             INSERT INTO commerce_fulfillments(id,order_id,number,fulfillment_date,created_by,created_at) VALUES \
             ('ful-neg-1','ord-neg-1','F-NEG-1','2026-11-02','maker-1',1), \
             ('ful-neg-2','ord-neg-2','F-NEG-2','2026-11-02','maker-1',1); \
             INSERT INTO commerce_returns(id,company_id,branch_id,order_id,fulfillment_id,invoice_id,kind,number,return_date,reason,subtotal_minor,tax_minor,total_minor,requested_by,created_at,updated_at) VALUES \
             ('ret-neg-1','co','br','ord-neg-1','ful-neg-1','inv-1','customer_return','R-NEG-1','2026-11-03','Defect',100,0,100,'maker-1',1,1), \
             ('ret-neg-2','co2','br','ord-neg-2','ful-neg-2','inv-neg-2','customer_return','R-NEG-2','2026-11-03','Defect',100,0,100,'maker-1',1,1); \
             INSERT INTO finance_refund_obligations(id,company_id,branch_id,department_id,return_id,billing_correction_id,invoice_id,party_id,direction,currency,chart_id,balance_account_id,amount_minor,outstanding_minor,status,beneficiary_name,beneficiary_account,approval_reason,created_by,approved_by,approved_at,created_at,updated_at) VALUES \
             ('ref-neg-commerce','co','br',NULL,'ret-neg-1',NULL,'inv-1','cust-1','outgoing','THB','ch-1','acc-rec',100,100,'approved','Beneficiary','123-456','ok','maker-1','approver-1',2,1,1), \
             ('ref-neg-mislink','co',NULL,NULL,NULL,'corr-neg-mislink','inv-1','cust-1','outgoing','THB','ch-1','acc-rec',10000,10000,'approved','Beneficiary','123-456','ok','maker-1','approver-1',2,1,1), \
             ('ref-neg-xreturn','co','br',NULL,'ret-neg-2',NULL,'inv-neg-2','cust-neg-2','outgoing','THB','ch-1','acc-rec',100,100,'approved','Beneficiary','123-456','ok','maker-1','approver-1',2,1,1);",
        )
        .execute(&mut *tx)
        .await
        .unwrap();
        assert!(
            finance_refund_notification_statement(
                &mut tx,
                &company,
                "ref-neg-missing",
                "fneg1104-missing-treasury-001",
                treasury_message,
                "approver-1",
                "treasury",
            )
            .await
            .is_err()
        );
        let other_company = CompanyId::new("co2").unwrap();
        assert!(
            finance_refund_notification_statement(
                &mut tx,
                &other_company,
                "ref-neg-commerce",
                "fneg1104-xcompany-planner-001",
                treasury_message,
                "approver-1",
                "treasury",
            )
            .await
            .is_err()
        );
        assert_eq!(users_for(&mut tx, "ref-neg-commerce", treasury_message).await, Vec::<String>::new());
        assert_eq!(users_for(&mut tx, "ref-neg-missing", treasury_message).await, Vec::<String>::new());
        assert_eq!(
            rows_for(
                &mut tx,
                &company,
                "ref-neg-commerce",
                "fneg1104-commerce-treasury-001",
                treasury_message,
                "approver-1",
                "treasury",
            )
            .await,
            4
        );
        assert_eq!(
            users_for(&mut tx, "ref-neg-commerce", treasury_message).await,
            vec![
                "approver-2".to_owned(),
                "manager-1".to_owned(),
                "owner-1".to_owned(),
                "treasury-1".to_owned(),
            ]
        );
        assert_eq!(
            rows_for(
                &mut tx,
                &company,
                "ref-neg-commerce",
                "fneg1104-commerce-review-001",
                review_message,
                "approver-1",
                "review",
            )
            .await,
            4
        );
        assert_eq!(
            users_for(&mut tx, "ref-neg-commerce", review_message).await,
            vec![
                "approver-2".to_owned(),
                "maker-1".to_owned(),
                "manager-1".to_owned(),
                "owner-1".to_owned(),
            ]
        );
        assert_eq!(
            rows_for(
                &mut tx,
                &company,
                "ref-neg-mislink",
                "fneg1104-mislink-treasury-001",
                treasury_message,
                "approver-1",
                "treasury",
            )
            .await,
            0
        );
        assert_eq!(users_for(&mut tx, "ref-neg-mislink", treasury_message).await, Vec::<String>::new());
        assert_eq!(
            rows_for(
                &mut tx,
                &company,
                "ref-neg-mislink",
                "fneg1104-mislink-review-001",
                review_message,
                "approver-1",
                "review",
            )
            .await,
            0
        );
        assert_eq!(users_for(&mut tx, "ref-neg-mislink", review_message).await, Vec::<String>::new());
        assert_eq!(
            rows_for(
                &mut tx,
                &company,
                "ref-neg-mislink",
                "fneg1104-mislink-approval-001",
                approval_message,
                "approver-1",
                "approval",
            )
            .await,
            0
        );
        assert_eq!(users_for(&mut tx, "ref-neg-mislink", approval_message).await, Vec::<String>::new());
        assert_eq!(
            rows_for(
                &mut tx,
                &company,
                "ref-neg-mislink",
                "fcombo1109-mislink-completed-001",
                completed_message,
                "approver-1",
                "completed",
            )
            .await,
            0
        );
        assert_eq!(users_for(&mut tx, "ref-neg-mislink", completed_message).await, Vec::<String>::new());
        assert_eq!(
            rows_for(
                &mut tx,
                &company,
                "ref-neg-xreturn",
                "fneg1104-xreturn-treasury-001",
                treasury_message,
                "approver-1",
                "treasury",
            )
            .await,
            0
        );
        assert_eq!(users_for(&mut tx, "ref-neg-xreturn", treasury_message).await, Vec::<String>::new());
        assert_eq!(
            rows_for(
                &mut tx,
                &company,
                "ref-neg-xreturn",
                "fneg1104-xreturn-review-001",
                review_message,
                "approver-1",
                "review",
            )
            .await,
            0
        );
        assert_eq!(users_for(&mut tx, "ref-neg-xreturn", review_message).await, Vec::<String>::new());
        assert_eq!(
            rows_for(
                &mut tx,
                &company,
                "ref-neg-xreturn",
                "fneg1104-xreturn-approval-001",
                approval_message,
                "approver-1",
                "approval",
            )
            .await,
            0
        );
        assert_eq!(users_for(&mut tx, "ref-neg-xreturn", approval_message).await, Vec::<String>::new());
        assert_eq!(
            rows_for(
                &mut tx,
                &company,
                "ref-neg-xreturn",
                "fcombo1109-xreturn-completed-001",
                completed_message,
                "approver-1",
                "completed",
            )
            .await,
            0
        );
        assert_eq!(users_for(&mut tx, "ref-neg-xreturn", completed_message).await, Vec::<String>::new());
        let mislink_total: i64 = sqlx::query_scalar(
            "SELECT count(*)::bigint FROM staff_notifications WHERE record_type='refund' AND record_id='ref-neg-mislink'",
        )
        .fetch_one(&mut *tx)
        .await
        .unwrap();
        assert_eq!(mislink_total, 0);
        let xreturn_total: i64 = sqlx::query_scalar(
            "SELECT count(*)::bigint FROM staff_notifications WHERE record_type='refund' AND record_id='ref-neg-xreturn'",
        )
        .fetch_one(&mut *tx)
        .await
        .unwrap();
        assert_eq!(xreturn_total, 0);
        sqlx::raw_sql("SAVEPOINT orphan_insert")
            .execute(&mut *tx)
            .await
            .unwrap();
        assert!(
            sqlx::query(
                "INSERT INTO finance_refund_obligations(id,company_id,branch_id,department_id,return_id,billing_correction_id,invoice_id,party_id,direction,currency,chart_id,balance_account_id,amount_minor,outstanding_minor,status,beneficiary_name,beneficiary_account,approval_reason,created_by,approved_by,approved_at,created_at,updated_at) VALUES ('ref-neg-orphan','co',NULL,NULL,NULL,NULL,'inv-1','cust-1','outgoing','THB','ch-1','acc-rec',100,100,'approved','Beneficiary','123-456','ok','maker-1','approver-1',2,1,1)",
            )
            .execute(&mut *tx)
            .await
            .is_err()
        );
        sqlx::raw_sql("ROLLBACK TO SAVEPOINT orphan_insert")
            .execute(&mut *tx)
            .await
            .unwrap();
        sqlx::raw_sql("RELEASE SAVEPOINT orphan_insert")
            .execute(&mut *tx)
            .await
            .unwrap();
        let orphan_total: i64 = sqlx::query_scalar(
            "SELECT count(*)::bigint FROM staff_notifications WHERE record_type='refund' AND record_id='ref-neg-orphan'",
        )
        .fetch_one(&mut *tx)
        .await
        .unwrap();
        assert_eq!(orphan_total, 0);
        let orphan_rows: i64 = sqlx::query_scalar(
            "SELECT count(*)::bigint FROM finance_refund_obligations WHERE id='ref-neg-orphan'",
        )
        .fetch_one(&mut *tx)
        .await
        .unwrap();
        assert_eq!(orphan_rows, 0);
        tx.rollback().await.unwrap();
        assert_eq!(baseline_counts(&pool).await, base);
    })
    .await;
}

#[tokio::test]
async fn billing_refund_inbox_recipient_postgres_legs() {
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
                &CommandKey::new("nbox43-prep-001").unwrap(),
                "bill-1",
                &correction_input(),
                10,
            )
            .await
            .unwrap();
            assert_eq!(prepared.status, "draft");
            assert_eq!(prepared.version, 1);
            assert_eq!(prepared.credit_total, "100.00");
            sqlx::query(
                "INSERT INTO money_transaction_snapshots(company_id,source_type,source_id,amount_kind,transaction_date,currency,currency_scale,amount_units,usd_units,fx_rate_id,used_latest_fallback,captured_at) VALUES('co','finance_invoice','inv-1','total','2026-01-15'::date,'THB',2,10000::numeric,10000::numeric,NULL,false,1)",
            )
            .execute(&mut *tx)
            .await
            .unwrap();
            sqlx::query(
                "INSERT INTO company_fx_rates(id,company_id,currency,effective_date,currency_per_usd,confirmed_by,confirmed_at,note) VALUES('fx-nbox43-001','co','THB','2026-01-01',36,'maker-1',1,'')",
            )
            .execute(&mut *tx)
            .await
            .unwrap();
            let posted = post_billing_correction(
                &mut tx,
                &approver(),
                &approve_facts(),
                &CommandKey::new("nbox43-post-001").unwrap(),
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
            let refund_id = format!("refund-{}", prepared.id);
            let recipients: Vec<String> = sqlx::query_scalar(
                "SELECT user_id FROM staff_notifications WHERE record_type='refund' AND record_id=$1 ORDER BY user_id",
            )
            .bind(&refund_id)
            .fetch_all(&mut *tx)
            .await
            .unwrap();
            assert_eq!(
                recipients,
                vec![
                    "approver-2".to_owned(),
                    "manager-1".to_owned(),
                    "owner-1".to_owned()
                ]
            );
            let companies: Vec<String> = sqlx::query_scalar(
                "SELECT DISTINCT company_id FROM staff_notifications WHERE record_type='refund' AND record_id=$1 ORDER BY company_id",
            )
            .bind(&refund_id)
            .fetch_all(&mut *tx)
            .await
            .unwrap();
            assert_eq!(companies, vec!["co".to_owned()]);
            let posted_counts = counts_in_tx(&mut tx).await;
            assert_eq!(posted_counts.4, base.4 + 1);
            let company = CompanyId::new("co").unwrap();
            let planner_approval = finance_refund_notification_statement(
                &mut tx,
                &company,
                &refund_id,
                "nbox43-plan-approval-001",
                "Reviewed billing credit requires independent refund beneficiary approval",
                "approver-1",
                "approval",
            )
            .await
            .unwrap();
            assert_notification_sqlstate(&mut tx, &planner_approval, "23505").await;
            assert_refund_deliveries(
                &mut tx, &refund_id, 1, "nbox43-post-001", &["approver-2", "manager-1", "owner-1"],
            )
            .await;
            let planner_recipients: Vec<String> = sqlx::query_scalar(
                "SELECT DISTINCT user_id FROM staff_notifications WHERE record_type='refund' AND record_id=$1 AND message='Reviewed billing credit requires independent refund beneficiary approval' ORDER BY user_id",
            )
            .bind(&refund_id)
            .fetch_all(&mut *tx)
            .await
            .unwrap();
            assert_eq!(
                planner_recipients,
                vec![
                    "approver-2".to_owned(),
                    "manager-1".to_owned(),
                    "owner-1".to_owned()
                ]
            );
            let manager_staff: i64 = sqlx::query_scalar(
                "SELECT count(*)::bigint FROM staff_notifications WHERE record_type='refund' AND record_id=$1 AND user_id=$2",
            )
            .bind(&refund_id)
            .bind("manager-1")
            .fetch_one(&mut *tx)
            .await
            .unwrap();
            assert_eq!(manager_staff, 1);
            let other_staff: i64 = sqlx::query_scalar(
                "SELECT count(*)::bigint FROM staff_notifications WHERE record_type='refund' AND record_id=$1 AND user_id=$2",
            )
            .bind(&refund_id)
            .bind("other-approver")
            .fetch_one(&mut *tx)
            .await
            .unwrap();
            assert_eq!(other_staff, 0);
            let revoked_staff: i64 = sqlx::query_scalar(
                "SELECT count(*)::bigint FROM staff_notifications WHERE record_type='refund' AND record_id=$1 AND user_id=$2",
            )
            .bind(&refund_id)
            .bind("revoked-approver")
            .fetch_one(&mut *tx)
            .await
            .unwrap();
            assert_eq!(revoked_staff, 0);
            let manager_inbox: i64 = sqlx::query_scalar(
                "SELECT count(*)::bigint FROM inbox_deliveries d \
                 JOIN inbox_events e ON e.id=d.event_id AND e.company_id=d.company_id \
                 WHERE d.company_id='co' AND e.source_type='refund' AND e.source_id=$1 AND d.user_id=$2 \
                 AND e.preview='Reviewed billing credit requires independent refund beneficiary approval'",
            )
            .bind(&refund_id)
            .bind("manager-1")
            .fetch_one(&mut *tx)
            .await
            .unwrap();
            assert_eq!(manager_inbox, 1);
            let other_inbox: i64 = sqlx::query_scalar(
                "SELECT count(*)::bigint FROM inbox_deliveries d \
                 JOIN inbox_events e ON e.id=d.event_id AND e.company_id=d.company_id \
                 WHERE e.source_type='refund' AND e.source_id=$1 AND d.user_id=$2 \
                 AND e.preview='Reviewed billing credit requires independent refund beneficiary approval'",
            )
            .bind(&refund_id)
            .bind("other-approver")
            .fetch_one(&mut *tx)
            .await
            .unwrap();
            assert_eq!(other_inbox, 0);
            let revoked_inbox: i64 = sqlx::query_scalar(
                "SELECT count(*)::bigint FROM inbox_deliveries d \
                 JOIN inbox_events e ON e.id=d.event_id AND e.company_id=d.company_id \
                 WHERE d.company_id='co' AND e.source_type='refund' AND e.source_id=$1 AND d.user_id=$2 \
                 AND e.preview='Reviewed billing credit requires independent refund beneficiary approval'",
            )
            .bind(&refund_id)
            .bind("revoked-approver")
            .fetch_one(&mut *tx)
            .await
            .unwrap();
            assert_eq!(revoked_inbox, 0);
            let other_company = CompanyId::new("co2").unwrap();
            let wrong_company = plan_finance_refund_notification_statement(
                &other_company,
                &refund_id,
                "nbox43-xcompany-001",
                "Reviewed billing credit requires independent refund beneficiary approval",
                "approver-1",
                "approval",
            )
            .unwrap();
            assert_notification_sqlstate(&mut tx, &wrong_company, "22012").await;
            assert_eq!(counts_in_tx(&mut tx).await, posted_counts);
            tx.rollback().await.unwrap();
        }
        assert_eq!(baseline_counts(&pool).await, base);
    })
    .await;
}

fn refund_treasury() -> RefundCommandActor {
    RefundCommandActor {
        user_id: "treasury-1".to_owned(),
        assignment_id: "assign-treasury".to_owned(),
        role: "treasury".to_owned(),
        authority: None,
        iam: None,
        holding_id: "acme".to_owned(),
        company_id: "co".to_owned(),
        branch_id: None,
        department_id: None,
    }
}

fn refund_treasury_facts() -> RefundCommandFacts {
    RefundCommandFacts {
        has_read_permission: true,
        has_pay_permission: true,
        has_write_permission: false,
        has_approve_permission: false,
        purchased: true,
        strict_purchased: false,
        authority_current: true,
        holding_scoped: false,
        enforcement_disabled: false,
    }
}

#[tokio::test]
async fn billing_refund_bank_confirmation_postgres_legs() {
    fixture::with_database(4, |pool| async move {
        seed(&pool).await;
        let input = RefundConfirmationInput {
            expected_version: 1,
            bank_transaction_id: "bank-bconfirm37".to_owned(),
            bank_version: 1,
            period_id: "per-1".to_owned(),
            bank_reference: "BKREF-B37".to_owned(),
            evidence: "Statement line matched".to_owned(),
            attachment_set_ids: Vec::new(),
        };
        let key = CommandKey::new("billtestbconfirm37-confirm-001").unwrap();
        let ports = RefundCommandPorts::default();
        let treasury = refund_treasury();
        let facts = refund_treasury_facts();
        let mut conn = pool.raw().acquire().await.unwrap();
        let mut tx = conn
            .begin_with("BEGIN ISOLATION LEVEL SERIALIZABLE")
            .await
            .unwrap();
        sqlx::raw_sql(
            "INSERT INTO finance_billing_corrections(id,company_id,billing_run_id,invoice_id,number,entry_date,period_id,input_json,result_json,source_hash,source_json,subtotal_minor,tax_minor,total_minor,credited_minor,refund_minor,status,prepared_by,reason,created_at,updated_at) VALUES ('corr-bconfirm37','co','bill-1','inv-1','BC-B37','2026-06-15','per-1','{}','{}','corr-bconfirm37-hash','{}',10000,0,10000,0,10000,'draft','maker-1','Bank confirmation fixture',1,1); \
             INSERT INTO finance_refund_obligations(id,company_id,branch_id,department_id,return_id,billing_correction_id,invoice_id,party_id,direction,currency,chart_id,balance_account_id,amount_minor,outstanding_minor,status,beneficiary_name,beneficiary_account,approval_reason,created_by,approved_by,approved_at,version,created_at,updated_at) VALUES ('ref-bconfirm37','co',NULL,NULL,NULL,'corr-bconfirm37','inv-1','cust-1','outgoing','THB','ch-1','acc-rec',4000,4000,'approved','Beneficiary','123-456','Verified beneficiary','maker-1','approver-1',2,2,1,1); \
             INSERT INTO finance_refund_instructions(id,obligation_id,company_id,amount_minor,planned_date,bank_account,cash_account_id,status,export_hash,export_command_id,exported_at,bank_reference,evidence,payment_id,bank_transaction_id,prepared_by,resolved_by,version,created_at,updated_at) VALUES ('rins-bconfirm37','ref-bconfirm37','co',4000,'2026-06-01','bank-acc-1','acc-def','exported','export-hash-bconfirm37',NULL,NULL,NULL,NULL,NULL,NULL,'treasury-1',NULL,1,1,1); \
             INSERT INTO finance_bank_statements(id,company_id,bank_account,statement_number,statement_date,opening_minor,closing_minor,status,source_hash,version,imported_by,created_at) VALUES ('stmt-bconfirm37','co','bank-acc-1','ST-B37','2026-06-02',0,-4000,'imported','stmt-hash-bconfirm37',1,'treasury-1',1); \
             INSERT INTO finance_bank_transactions(id,statement_id,company_id,transaction_date,external_id,description,amount_minor,currency,match_status,matched_type,matched_id,version) VALUES ('bank-bconfirm37','stmt-bconfirm37','co','2026-06-02','ext-bconfirm37-1','Refund payout',-4000,'THB','unmatched',NULL,NULL,1);",
        )
        .execute(&mut *tx)
        .await
        .unwrap();
        lock_finance_refund_command_sources(&mut tx).await.unwrap();
        sqlx::raw_sql(
            "INSERT INTO company_fx_rates(id,company_id,currency,effective_date,currency_per_usd,confirmed_by,confirmed_at,note) VALUES('fx-bconfirm37','co','THB','2026-01-01',36,'maker-1',1,'');",
        )
        .execute(&mut *tx)
        .await
        .unwrap();
        let confirmed = confirm_refund_instruction(
            &mut tx,
            &treasury,
            &facts,
            &ports,
            RefundConfirm {
                command: &key,
                instruction_id: "rins-bconfirm37",
                input: &input,
                now: 40,
            },
        )
        .await
        .unwrap();
        assert_eq!(confirmed.id, "rins-bconfirm37");
        assert_eq!(confirmed.status, "confirmed");
        assert_eq!(confirmed.version, 2);
        assert_eq!(
            confirmed.payment_id,
            "refund-payment-billtestbconfirm37-confirm-001"
        );
        assert_eq!(confirmed.bank_transaction_id, "bank-bconfirm37");
        assert_eq!(confirmed.fx_journal_id, None);
        assert_eq!(confirmed.base_carrying_minor, 4000);
        assert_eq!(confirmed.cash_base_minor, 4000);
        assert_eq!(confirmed.realized_fx_minor, 0);
        let settled: (String, i64, i64) = sqlx::query_as(
            "SELECT status,outstanding_minor,version FROM finance_refund_obligations WHERE id='ref-bconfirm37'",
        )
        .fetch_one(&mut *tx)
        .await
        .unwrap();
        assert_eq!(settled, ("settled".to_owned(), 0, 3));
        let deliveries: Vec<(String, String, i64)> = sqlx::query_as(
            "SELECT id,user_id,record_version FROM staff_notifications WHERE record_type='refund' AND record_id='ref-bconfirm37' AND message='Refund bank evidence matched: review the remaining obligation' ORDER BY user_id",
        )
        .fetch_all(&mut *tx)
        .await
        .unwrap();
        assert_eq!(
            deliveries,
            vec![
                (
                    "billtestbconfirm37-confirm-001-approver-1".to_owned(),
                    "approver-1".to_owned(),
                    3,
                ),
                (
                    "billtestbconfirm37-confirm-001-maker-1".to_owned(),
                    "maker-1".to_owned(),
                    3,
                ),
            ]
        );
        tx.commit().await.unwrap();
        let mut replay_tx = conn
            .begin_with("BEGIN ISOLATION LEVEL SERIALIZABLE")
            .await
            .unwrap();
        lock_finance_refund_command_sources(&mut replay_tx)
            .await
            .unwrap();
        let replayed = confirm_refund_instruction(
            &mut replay_tx,
            &treasury,
            &facts,
            &ports,
            RefundConfirm {
                command: &key,
                instruction_id: "rins-bconfirm37",
                input: &input,
                now: 40,
            },
        )
        .await
        .unwrap();
        assert_eq!(replayed, confirmed);
        let after: (String, i64, i64) = sqlx::query_as(
            "SELECT status,outstanding_minor,version FROM finance_refund_obligations WHERE id='ref-bconfirm37'",
        )
        .fetch_one(&mut *replay_tx)
        .await
        .unwrap();
        assert_eq!(after, settled);
        let after_deliveries: Vec<(String, String, i64)> = sqlx::query_as(
            "SELECT id,user_id,record_version FROM staff_notifications WHERE record_type='refund' AND record_id='ref-bconfirm37' AND message='Refund bank evidence matched: review the remaining obligation' ORDER BY user_id",
        )
        .fetch_all(&mut *replay_tx)
        .await
        .unwrap();
        assert_eq!(after_deliveries, deliveries);
        let receipt_count: i64 = sqlx::query_scalar(
            "SELECT count(*)::bigint FROM command_receipts WHERE command_id='billtestbconfirm37-confirm-001' AND operation='finance.refund.confirm'",
        )
        .fetch_one(&mut *replay_tx)
        .await
        .unwrap();
        assert_eq!(receipt_count, 1);
        let matched: (String, Option<String>, i64, String, i64) = sqlx::query_as(
            "SELECT t.match_status,t.matched_id,t.version,i.status,i.version FROM finance_bank_transactions t JOIN finance_refund_instructions i ON i.bank_transaction_id=t.id WHERE t.id='bank-bconfirm37'",
        )
        .fetch_one(&mut *replay_tx)
        .await
        .unwrap();
        assert_eq!(
            matched,
            (
                "matched".to_owned(),
                Some("refund-payment-billtestbconfirm37-confirm-001".to_owned()),
                2,
                "confirmed".to_owned(),
                2,
            )
        );
    })
    .await;
}

#[tokio::test]
async fn billing_refund_revoked_originator_confirmation_postgres_legs() {
    fixture::with_database(4, |pool| async move {
        seed(&pool).await;
        let input = RefundConfirmationInput {
            expected_version: 1,
            bank_transaction_id: "bank-nrev24".to_owned(),
            bank_version: 1,
            period_id: "per-1".to_owned(),
            bank_reference: "BKREF-N24".to_owned(),
            evidence: "Statement line matched".to_owned(),
            attachment_set_ids: Vec::new(),
        };
        let key = CommandKey::new("nrev24-confirm-001").unwrap();
        let ports = RefundCommandPorts::default();
        let treasury = refund_treasury();
        let facts = refund_treasury_facts();
        let mut conn = pool.raw().acquire().await.unwrap();
        let mut tx = conn
            .begin_with("BEGIN ISOLATION LEVEL SERIALIZABLE")
            .await
            .unwrap();
        sqlx::raw_sql(
            "INSERT INTO finance_billing_corrections(id,company_id,billing_run_id,invoice_id,number,entry_date,period_id,input_json,result_json,source_hash,source_json,subtotal_minor,tax_minor,total_minor,credited_minor,refund_minor,status,prepared_by,reason,created_at,updated_at) VALUES ('corr-nrev24','co','bill-1','inv-1','BC-N24','2026-06-15','per-1','{}','{}','corr-nrev24-hash','{}',10000,0,10000,0,10000,'draft','maker-1','Bank confirmation fixture',1,1); \
             INSERT INTO finance_refund_obligations(id,company_id,branch_id,department_id,return_id,billing_correction_id,invoice_id,party_id,direction,currency,chart_id,balance_account_id,amount_minor,outstanding_minor,status,beneficiary_name,beneficiary_account,approval_reason,created_by,approved_by,approved_at,version,created_at,updated_at) VALUES ('ref-nrev24','co',NULL,NULL,NULL,'corr-nrev24','inv-1','cust-1','outgoing','THB','ch-1','acc-rec',4000,4000,'approved','Beneficiary','123-456','Verified beneficiary','maker-1','approver-1',2,2,1,1); \
             INSERT INTO finance_refund_instructions(id,obligation_id,company_id,amount_minor,planned_date,bank_account,cash_account_id,status,export_hash,export_command_id,exported_at,bank_reference,evidence,payment_id,bank_transaction_id,prepared_by,resolved_by,version,created_at,updated_at) VALUES ('rins-nrev24','ref-nrev24','co',4000,'2026-06-01','bank-acc-1','acc-def','exported','export-hash-nrev24',NULL,NULL,NULL,NULL,NULL,NULL,'treasury-1',NULL,1,1,1); \
             INSERT INTO finance_bank_statements(id,company_id,bank_account,statement_number,statement_date,opening_minor,closing_minor,status,source_hash,version,imported_by,created_at) VALUES ('stmt-nrev24','co','bank-acc-1','ST-N24','2026-06-02',0,-4000,'imported','stmt-hash-nrev24',1,'treasury-1',1); \
             INSERT INTO finance_bank_transactions(id,statement_id,company_id,transaction_date,external_id,description,amount_minor,currency,match_status,matched_type,matched_id,version) VALUES ('bank-nrev24','stmt-nrev24','co','2026-06-02','ext-nrev24-1','Refund payout',-4000,'THB','unmatched',NULL,NULL,1);",
        )
        .execute(&mut *tx)
        .await
        .unwrap();
        lock_finance_refund_command_sources(&mut tx).await.unwrap();
        sqlx::raw_sql(
            "INSERT INTO company_fx_rates(id,company_id,currency,effective_date,currency_per_usd,confirmed_by,confirmed_at,note) VALUES('fx-nrev24','co','THB','2026-01-01',36,'maker-1',1,'');",
        )
        .execute(&mut *tx)
        .await
        .unwrap();
        let revoked = sqlx::query(
            "UPDATE assignments SET revoked_at=1,version=version+1 WHERE id='assign-maker' AND company_id='co'",
        )
        .execute(&mut *tx)
        .await
        .unwrap();
        assert_eq!(revoked.rows_affected(), 1);
        let confirmed = confirm_refund_instruction(
            &mut tx,
            &treasury,
            &facts,
            &ports,
            RefundConfirm {
                command: &key,
                instruction_id: "rins-nrev24",
                input: &input,
                now: 40,
            },
        )
        .await
        .unwrap();
        assert_eq!(confirmed.id, "rins-nrev24");
        assert_eq!(confirmed.status, "confirmed");
        assert_eq!(confirmed.version, 2);
        assert_eq!(confirmed.payment_id, "refund-payment-nrev24-confirm-001");
        assert_eq!(confirmed.bank_transaction_id, "bank-nrev24");
        assert_eq!(confirmed.fx_journal_id, None);
        assert_eq!(confirmed.base_carrying_minor, 4000);
        assert_eq!(confirmed.cash_base_minor, 4000);
        assert_eq!(confirmed.realized_fx_minor, 0);
        let settled: (String, i64, i64) = sqlx::query_as(
            "SELECT status,outstanding_minor,version FROM finance_refund_obligations WHERE id='ref-nrev24'",
        )
        .fetch_one(&mut *tx)
        .await
        .unwrap();
        assert_eq!(settled, ("settled".to_owned(), 0, 3));
        let deliveries: Vec<(String, String, i64)> = sqlx::query_as(
            "SELECT id,user_id,record_version FROM staff_notifications WHERE record_type='refund' AND record_id='ref-nrev24' AND message='Refund bank evidence matched: review the remaining obligation' ORDER BY user_id",
        )
        .fetch_all(&mut *tx)
        .await
        .unwrap();
        assert_eq!(
            deliveries,
            vec![(
                "nrev24-confirm-001-approver-1".to_owned(),
                "approver-1".to_owned(),
                3,
            )]
        );
        let approver_staff: i64 = sqlx::query_scalar(
            "SELECT count(*)::bigint FROM staff_notifications WHERE record_type='refund' AND record_id='ref-nrev24' AND user_id='approver-1' AND message='Refund bank evidence matched: review the remaining obligation'",
        )
        .fetch_one(&mut *tx)
        .await
        .unwrap();
        assert_eq!(approver_staff, 1);
        let maker_staff: i64 = sqlx::query_scalar(
            "SELECT count(*)::bigint FROM staff_notifications WHERE record_type='refund' AND record_id='ref-nrev24' AND user_id='maker-1' AND message='Refund bank evidence matched: review the remaining obligation'",
        )
        .fetch_one(&mut *tx)
        .await
        .unwrap();
        assert_eq!(maker_staff, 0);
        tx.commit().await.unwrap();
        let mut replay_tx = conn
            .begin_with("BEGIN ISOLATION LEVEL SERIALIZABLE")
            .await
            .unwrap();
        lock_finance_refund_command_sources(&mut replay_tx)
            .await
            .unwrap();
        let replayed = confirm_refund_instruction(
            &mut replay_tx,
            &treasury,
            &facts,
            &ports,
            RefundConfirm {
                command: &key,
                instruction_id: "rins-nrev24",
                input: &input,
                now: 40,
            },
        )
        .await
        .unwrap();
        assert_eq!(replayed, confirmed);
        let after: (String, i64, i64) = sqlx::query_as(
            "SELECT status,outstanding_minor,version FROM finance_refund_obligations WHERE id='ref-nrev24'",
        )
        .fetch_one(&mut *replay_tx)
        .await
        .unwrap();
        assert_eq!(after, settled);
        let after_deliveries: Vec<(String, String, i64)> = sqlx::query_as(
            "SELECT id,user_id,record_version FROM staff_notifications WHERE record_type='refund' AND record_id='ref-nrev24' AND message='Refund bank evidence matched: review the remaining obligation' ORDER BY user_id",
        )
        .fetch_all(&mut *replay_tx)
        .await
        .unwrap();
        assert_eq!(after_deliveries, deliveries);
        let maker_after_replay: i64 = sqlx::query_scalar(
            "SELECT count(*)::bigint FROM staff_notifications WHERE record_type='refund' AND record_id='ref-nrev24' AND user_id='maker-1'",
        )
        .fetch_one(&mut *replay_tx)
        .await
        .unwrap();
        assert_eq!(maker_after_replay, 0);
        let receipt_count: i64 = sqlx::query_scalar(
            "SELECT count(*)::bigint FROM command_receipts WHERE command_id='nrev24-confirm-001' AND operation='finance.refund.confirm'",
        )
        .fetch_one(&mut *replay_tx)
        .await
        .unwrap();
        assert_eq!(receipt_count, 1);
        let matched: (String, Option<String>, i64, String, i64) = sqlx::query_as(
            "SELECT t.match_status,t.matched_id,t.version,i.status,i.version FROM finance_bank_transactions t JOIN finance_refund_instructions i ON i.bank_transaction_id=t.id WHERE t.id='bank-nrev24'",
        )
        .fetch_one(&mut *replay_tx)
        .await
        .unwrap();
        assert_eq!(
            matched,
            (
                "matched".to_owned(),
                Some("refund-payment-nrev24-confirm-001".to_owned()),
                2,
                "confirmed".to_owned(),
                2,
            )
        );
    })
    .await;
}


#[tokio::test]
async fn billing_refund_prepare_instruction_postgres_legs() {
    fixture::with_database(4, |pool| async move {
        seed(&pool).await;
        let key = CommandKey::new("billtestprepare37-prepare-001").unwrap();
        let treasury = refund_treasury();
        let facts = refund_treasury_facts();
        let input = RefundInstructionInput {
            expected_version: 2,
            amount: "40.00".to_owned(),
            planned_date: "2026-06-15".to_owned(),
            bank_account: "acc-bank37".to_owned(),
            cash_account_id: "acc-bank37".to_owned(),
            fx_gain_account_id: None,
            fx_loss_account_id: None,
        };
        let mut conn = pool.raw().acquire().await.unwrap();
        let mut tx = conn
            .begin_with("BEGIN ISOLATION LEVEL SERIALIZABLE")
            .await
            .unwrap();
        sqlx::raw_sql(
            "INSERT INTO finance_accounts(id,chart_id,company_id,code,name,category,currency,control_kind,status,created_at,updated_at) VALUES ('acc-bank37','ch-1','co','111','Bank','asset','THB','bank','active',0,0); \
             INSERT INTO finance_billing_corrections(id,company_id,billing_run_id,invoice_id,number,entry_date,period_id,input_json,result_json,source_hash,source_json,subtotal_minor,tax_minor,total_minor,credited_minor,refund_minor,status,prepared_by,reason,created_at,updated_at) VALUES ('corr-prepare37','co','bill-1','inv-1','BC-P37','2026-06-15','per-1','{}','{}','corr-prepare37-hash','{}',10000,0,10000,0,10000,'draft','maker-1','Prepare fixture',1,1); \
             INSERT INTO finance_refund_obligations(id,company_id,branch_id,department_id,return_id,billing_correction_id,invoice_id,party_id,direction,currency,chart_id,balance_account_id,amount_minor,outstanding_minor,status,beneficiary_name,beneficiary_account,approval_reason,created_by,approved_by,approved_at,version,created_at,updated_at) VALUES ('ref-prepare37','co',NULL,NULL,NULL,'corr-prepare37','inv-1','cust-1','outgoing','THB','ch-1','acc-rec',4000,4000,'approved','Beneficiary','123-456','Verified beneficiary','maker-1','approver-1',2,2,1,1); \
             INSERT INTO company_fx_rates(id,company_id,currency,effective_date,currency_per_usd,confirmed_by,confirmed_at,note) VALUES ('fx-prepare37','co','THB','2026-01-01',36,'maker-1',1,'');",
        )
        .execute(&mut *tx)
        .await
        .unwrap();
        lock_finance_refund_command_sources(&mut tx).await.unwrap();
        let prepared = prepare_refund_instruction(
            &mut tx,
            &treasury,
            &facts,
            &key,
            "ref-prepare37",
            &input,
            40,
        )
        .await
        .unwrap();
        assert_eq!(
            prepared.id,
            "refund-instruction-billtestprepare37-prepare-001"
        );
        assert_eq!(prepared.obligation_id, "ref-prepare37");
        assert_eq!(prepared.status, "prepared");
        assert_eq!(prepared.version, 1);
        let instruction: (i64, String, String, String, String) = sqlx::query_as(
            "SELECT amount_minor,planned_date::text,bank_account,cash_account_id,prepared_by FROM finance_refund_instructions WHERE id='refund-instruction-billtestprepare37-prepare-001'",
        )
        .fetch_one(&mut *tx)
        .await
        .unwrap();
        assert_eq!(
            instruction,
            (
                4000,
                "2026-06-15".to_owned(),
                "acc-bank37".to_owned(),
                "acc-bank37".to_owned(),
                "treasury-1".to_owned(),
            )
        );
        let obligation: (String, i64, i64) = sqlx::query_as(
            "SELECT status,outstanding_minor,version FROM finance_refund_obligations WHERE id='ref-prepare37'",
        )
        .fetch_one(&mut *tx)
        .await
        .unwrap();
        assert_eq!(obligation, ("approved".to_owned(), 4000, 3));
        let snapshot: (String, String, Option<String>, bool) = sqlx::query_as(
            "SELECT amount_units::text,usd_units::text,fx_rate_id,used_latest_fallback FROM money_transaction_snapshots WHERE company_id='co' AND source_type='finance_refund_instruction' AND source_id='refund-instruction-billtestprepare37-prepare-001' AND amount_kind='prepared'",
        )
        .fetch_one(&mut *tx)
        .await
        .unwrap();
        assert_eq!(
            snapshot,
            (
                "4000".to_owned(),
                "111".to_owned(),
                Some("fx-prepare37".to_owned()),
                false,
            )
        );
        tx.commit().await.unwrap();
        let mut replay_tx = conn
            .begin_with("BEGIN ISOLATION LEVEL SERIALIZABLE")
            .await
            .unwrap();
        lock_finance_refund_command_sources(&mut replay_tx)
            .await
            .unwrap();
        let replayed = prepare_refund_instruction(
            &mut replay_tx,
            &treasury,
            &facts,
            &key,
            "ref-prepare37",
            &input,
            40,
        )
        .await
        .unwrap();
        assert_eq!(replayed, prepared);
        let receipt_count: i64 = sqlx::query_scalar(
            "SELECT count(*)::bigint FROM command_receipts WHERE command_id='billtestprepare37-prepare-001' AND operation='finance.refund.prepare'",
        )
        .fetch_one(&mut *replay_tx)
        .await
        .unwrap();
        assert_eq!(receipt_count, 1);
        let instruction_count: i64 = sqlx::query_scalar(
            "SELECT count(*)::bigint FROM finance_refund_instructions WHERE obligation_id='ref-prepare37'",
        )
        .fetch_one(&mut *replay_tx)
        .await
        .unwrap();
        assert_eq!(instruction_count, 1);
        let snapshot_count: i64 = sqlx::query_scalar(
            "SELECT count(*)::bigint FROM money_transaction_snapshots WHERE source_type='finance_refund_instruction' AND source_id='refund-instruction-billtestprepare37-prepare-001' AND amount_kind='prepared'",
        )
        .fetch_one(&mut *replay_tx)
        .await
        .unwrap();
        assert_eq!(snapshot_count, 1);
        replay_tx.rollback().await.unwrap();
        let contend_key = CommandKey::new("billtestprepare37-contend-001").unwrap();
        let contend_id = "refund-instruction-billtestprepare37-contend-001";
        {
            let mut setup_tx = conn
                .begin_with("BEGIN ISOLATION LEVEL SERIALIZABLE")
                .await
                .unwrap();
            sqlx::raw_sql(
                "INSERT INTO finance_business_billing_runs(id,company_id,contract_id,root_id,contract_version,billing_key,service_from,service_to,input_json,result_json,source_hash,invoice_id,invoice_version,created_by,created_at,no_charge_status,parent_run_id,parent_version,bill_edition,contract_content_json,revision_reason) VALUES ('bill-contend37','co','contract-1','contract-1',3,'once-contend37','2026-01-01','2026-12-31','{\"invoiceDate\":\"2026-01-15\",\"dueDate\":\"2026-01-31\",\"usageUnits\":0,\"usageEvidence\":\"\"}','{\"subtotal\":\"100.00\",\"tax\":\"0.00\"}','bill-contend37-hash','inv-1',2,'maker-1',1,NULL,NULL,NULL,1,NULL,NULL); \
                 INSERT INTO finance_billing_corrections(id,company_id,billing_run_id,invoice_id,number,entry_date,period_id,input_json,result_json,source_hash,source_json,subtotal_minor,tax_minor,total_minor,credited_minor,refund_minor,status,prepared_by,reason,created_at,updated_at) VALUES ('corr-contend37','co','bill-contend37','inv-1','BC-C37','2026-06-15','per-1','{}','{}','corr-contend37-hash','{}',10000,0,10000,0,10000,'draft','maker-1','Contend fixture',1,1); \
                 INSERT INTO finance_refund_obligations(id,company_id,branch_id,department_id,return_id,billing_correction_id,invoice_id,party_id,direction,currency,chart_id,balance_account_id,amount_minor,outstanding_minor,status,beneficiary_name,beneficiary_account,approval_reason,created_by,approved_by,approved_at,version,created_at,updated_at) VALUES ('ref-contend37','co',NULL,NULL,NULL,'corr-contend37','inv-1','cust-1','outgoing','THB','ch-1','acc-rec',4000,4000,'approved','Beneficiary','123-456','Verified beneficiary','maker-1','approver-1',2,2,1,1);",
            )
            .execute(&mut *setup_tx)
            .await
            .unwrap();
            setup_tx.commit().await.unwrap();
        }
        let mut holder_conn = pool.raw().acquire().await.unwrap();
        let mut holder_tx = holder_conn.begin().await.unwrap();
        sqlx::raw_sql("LOCK TABLE public.money_transaction_snapshots IN SHARE MODE")
            .execute(&mut *holder_tx)
            .await
            .unwrap();
        let mut contend_tx = conn
            .begin_with("BEGIN ISOLATION LEVEL SERIALIZABLE")
            .await
            .unwrap();
        lock_finance_refund_command_sources(&mut contend_tx)
            .await
            .unwrap();
        let outcome = prepare_refund_instruction(
            &mut contend_tx,
            &treasury,
            &facts,
            &contend_key,
            "ref-contend37",
            &input,
            40,
        )
        .await;
        let contended = match outcome {
            Err(Error::Persistence(error)) => error,
            Err(Error::Business(error)) => {
                panic!("expected lock contention, got business {}", error.code)
            }
            Ok(_) => panic!("contended prepare unexpectedly succeeded"),
        };
        assert_eq!(contended.code, "PRE_SNAPSHOT_LOCK_CONTENDED");
        assert_eq!(contended.sql_state(), Some("55P03"));
        assert!(contended.retryable());
        contend_tx.rollback().await.unwrap();
        {
            let mut residue_tx = conn
                .begin_with("BEGIN ISOLATION LEVEL SERIALIZABLE")
                .await
                .unwrap();
            let obligation: (String, i64, i64) = sqlx::query_as(
                "SELECT status,outstanding_minor,version FROM finance_refund_obligations WHERE id='ref-contend37'",
            )
            .fetch_one(&mut *residue_tx)
            .await
            .unwrap();
            assert_eq!(obligation, ("approved".to_owned(), 4000, 2));
            let instructions: i64 = sqlx::query_scalar(
                "SELECT count(*)::bigint FROM finance_refund_instructions WHERE obligation_id='ref-contend37'",
            )
            .fetch_one(&mut *residue_tx)
            .await
            .unwrap();
            assert_eq!(instructions, 0);
            let snapshots: i64 = sqlx::query_scalar(
                "SELECT count(*)::bigint FROM money_transaction_snapshots WHERE source_type='finance_refund_instruction' AND source_id=$1 AND amount_kind='prepared'",
            )
            .bind(contend_id)
            .fetch_one(&mut *residue_tx)
            .await
            .unwrap();
            assert_eq!(snapshots, 0);
            let receipts: i64 = sqlx::query_scalar(
                "SELECT count(*)::bigint FROM command_receipts WHERE command_id='billtestprepare37-contend-001' AND operation='finance.refund.prepare'",
            )
            .fetch_one(&mut *residue_tx)
            .await
            .unwrap();
            assert_eq!(receipts, 0);
            residue_tx.rollback().await.unwrap();
        }
        holder_tx.rollback().await.unwrap();
        drop(holder_conn);
        let mut retry_tx = conn
            .begin_with("BEGIN ISOLATION LEVEL SERIALIZABLE")
            .await
            .unwrap();
        lock_finance_refund_command_sources(&mut retry_tx)
            .await
            .unwrap();
        let retried = prepare_refund_instruction(
            &mut retry_tx,
            &treasury,
            &facts,
            &contend_key,
            "ref-contend37",
            &input,
            40,
        )
        .await
        .unwrap();
        assert_eq!(retried.id, contend_id);
        assert_eq!(retried.obligation_id, "ref-contend37");
        assert_eq!(retried.status, "prepared");
        assert_eq!(retried.version, 1);
        let snapshot: (String, String, Option<String>, bool) = sqlx::query_as(
            "SELECT amount_units::text,usd_units::text,fx_rate_id,used_latest_fallback FROM money_transaction_snapshots WHERE company_id='co' AND source_type='finance_refund_instruction' AND source_id=$1 AND amount_kind='prepared'",
        )
        .bind(contend_id)
        .fetch_one(&mut *retry_tx)
        .await
        .unwrap();
        assert_eq!(
            snapshot,
            (
                "4000".to_owned(),
                "111".to_owned(),
                Some("fx-prepare37".to_owned()),
                false,
            )
        );
        retry_tx.commit().await.unwrap();
    })
    .await;
}

#[tokio::test]
async fn billing_refund_confirm_late_outbox_rollback_retry_replay_postgres_legs() {
    fixture::with_database(4, |pool| async move {
        seed(&pool).await;
        let input = RefundConfirmationInput {
            expected_version: 1,
            bank_transaction_id: "bank-rfout37".to_owned(),
            bank_version: 1,
            period_id: "per-1".to_owned(),
            bank_reference: "BKREF-RFOUT37".to_owned(),
            evidence: "Statement line matched".to_owned(),
            attachment_set_ids: Vec::new(),
        };
        let key = CommandKey::new("rfout37-confirm-001").unwrap();
        let ports = RefundCommandPorts::default();
        let treasury = refund_treasury();
        let facts = refund_treasury_facts();
        let mut conn = pool.raw().acquire().await.unwrap();
        let mut setup_tx = conn
            .begin_with("BEGIN ISOLATION LEVEL SERIALIZABLE")
            .await
            .unwrap();
        sqlx::raw_sql(
            "INSERT INTO finance_billing_corrections(id,company_id,billing_run_id,invoice_id,number,entry_date,period_id,input_json,result_json,source_hash,source_json,subtotal_minor,tax_minor,total_minor,credited_minor,refund_minor,status,prepared_by,reason,created_at,updated_at) VALUES ('corr-rfout37','co','bill-1','inv-1','BC-RFOUT37','2026-06-15','per-1','{}','{}','corr-rfout37-hash','{}',10000,0,10000,0,10000,'draft','maker-1','Bank confirmation fixture',1,1); \
             INSERT INTO finance_refund_obligations(id,company_id,branch_id,department_id,return_id,billing_correction_id,invoice_id,party_id,direction,currency,chart_id,balance_account_id,amount_minor,outstanding_minor,status,beneficiary_name,beneficiary_account,approval_reason,created_by,approved_by,approved_at,version,created_at,updated_at) VALUES ('ref-rfout37','co',NULL,NULL,NULL,'corr-rfout37','inv-1','cust-1','outgoing','THB','ch-1','acc-rec',4000,4000,'approved','Beneficiary','123-456','Verified beneficiary','maker-1','approver-1',2,2,1,1); \
             INSERT INTO finance_refund_instructions(id,obligation_id,company_id,amount_minor,planned_date,bank_account,cash_account_id,status,export_hash,export_command_id,exported_at,bank_reference,evidence,payment_id,bank_transaction_id,prepared_by,resolved_by,version,created_at,updated_at) VALUES ('rins-rfout37','ref-rfout37','co',4000,'2026-06-01','bank-acc-1','acc-def','exported','export-hash-rfout37',NULL,NULL,NULL,NULL,NULL,NULL,'treasury-1',NULL,1,1,1); \
             INSERT INTO finance_bank_statements(id,company_id,bank_account,statement_number,statement_date,opening_minor,closing_minor,status,source_hash,version,imported_by,created_at) VALUES ('stmt-rfout37','co','bank-acc-1','ST-RFOUT37','2026-06-02',0,-4000,'imported','stmt-hash-rfout37',1,'treasury-1',1); \
             INSERT INTO finance_bank_transactions(id,statement_id,company_id,transaction_date,external_id,description,amount_minor,currency,match_status,matched_type,matched_id,version) VALUES ('bank-rfout37','stmt-rfout37','co','2026-06-02','ext-rfout37-1','Refund payout',-4000,'THB','unmatched',NULL,NULL,1); \
             INSERT INTO company_fx_rates(id,company_id,currency,effective_date,currency_per_usd,confirmed_by,confirmed_at,note) VALUES('fx-rfout37','co','THB','2026-01-01',36,'maker-1',1,'');",
        )
        .execute(&mut *setup_tx)
        .await
        .unwrap();
        setup_tx.commit().await.unwrap();
        sqlx::raw_sql(
            "CREATE FUNCTION refund_outbox_fault37() RETURNS trigger LANGUAGE plpgsql AS $$ BEGIN RAISE EXCEPTION 'REFUND_CONFIRM_LATE_OUTBOX' USING ERRCODE='23514'; END; $$; \
             CREATE TRIGGER refund_outbox_fault37 AFTER INSERT ON outbox_events FOR EACH ROW WHEN (NEW.event_type='finance.refund.confirm') EXECUTE FUNCTION refund_outbox_fault37();",
        )
        .execute(pool.raw())
        .await
        .unwrap();
        let mut fault_tx = conn
            .begin_with("BEGIN ISOLATION LEVEL SERIALIZABLE")
            .await
            .unwrap();
        lock_finance_refund_command_sources(&mut fault_tx).await.unwrap();
        let outcome = confirm_refund_instruction(
            &mut fault_tx,
            &treasury,
            &facts,
            &ports,
            RefundConfirm {
                command: &key,
                instruction_id: "rins-rfout37",
                input: &input,
                now: 40,
            },
        )
        .await;
        assert!(outcome.is_err());
        fault_tx.rollback().await.unwrap();
        sqlx::raw_sql(
            "DROP TRIGGER refund_outbox_fault37 ON outbox_events; DROP FUNCTION refund_outbox_fault37();",
        )
        .execute(pool.raw())
        .await
        .unwrap();
        let instruction: (String, i64, Option<i64>, Option<i64>, Option<String>) = sqlx::query_as(
            "SELECT status,version,base_carrying_minor,cash_base_minor,payment_id FROM finance_refund_instructions WHERE id='rins-rfout37'",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(
            instruction,
            ("exported".to_owned(), 1, None, None, None)
        );
        let bank: (String, i64, Option<String>) = sqlx::query_as(
            "SELECT match_status,version,matched_id FROM finance_bank_transactions WHERE id='bank-rfout37'",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(bank, ("unmatched".to_owned(), 1, None));
        let obligation: (String, i64, i64, Option<i64>) = sqlx::query_as(
            "SELECT status,outstanding_minor,version,base_outstanding_minor FROM finance_refund_obligations WHERE id='ref-rfout37'",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(obligation, ("approved".to_owned(), 4000, 2, None));
        let journals: i64 = sqlx::query_scalar(
            "SELECT count(*)::bigint FROM finance_journals WHERE source_type IN ('return_refund','return_refund_fx') AND source_id='rins-rfout37'",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(journals, 0);
        let payment: i64 = sqlx::query_scalar(
            "SELECT count(*)::bigint FROM finance_payments WHERE id='refund-payment-rfout37-confirm-001'",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(payment, 0);
        let snapshot: i64 = sqlx::query_scalar(
            "SELECT count(*)::bigint FROM money_transaction_snapshots WHERE company_id='co' AND source_type='finance_payment' AND source_id='refund-payment-rfout37-confirm-001'",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(snapshot, 0);
        let receipt: i64 = sqlx::query_scalar(
            "SELECT count(*)::bigint FROM command_receipts WHERE command_id='rfout37-confirm-001'",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(receipt, 0);
        let audit: i64 = sqlx::query_scalar(
            "SELECT count(*)::bigint FROM audit_events WHERE command_id='rfout37-confirm-001'",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(audit, 0);
        let outbox: i64 = sqlx::query_scalar(
            "SELECT count(*)::bigint FROM outbox_events WHERE command_id='rfout37-confirm-001'",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(outbox, 0);
        let notifications: i64 = sqlx::query_scalar(
            "SELECT count(*)::bigint FROM staff_notifications WHERE id LIKE 'rfout37-confirm-001-%'",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(notifications, 0);
        let mut retry_tx = conn
            .begin_with("BEGIN ISOLATION LEVEL SERIALIZABLE")
            .await
            .unwrap();
        lock_finance_refund_command_sources(&mut retry_tx).await.unwrap();
        let confirmed = confirm_refund_instruction(
            &mut retry_tx,
            &treasury,
            &facts,
            &ports,
            RefundConfirm {
                command: &key,
                instruction_id: "rins-rfout37",
                input: &input,
                now: 40,
            },
        )
        .await
        .unwrap();
        assert_eq!(confirmed.id, "rins-rfout37");
        assert_eq!(confirmed.status, "confirmed");
        assert_eq!(confirmed.version, 2);
        assert_eq!(
            confirmed.payment_id,
            "refund-payment-rfout37-confirm-001"
        );
        assert_eq!(confirmed.bank_transaction_id, "bank-rfout37");
        assert_eq!(confirmed.fx_journal_id, None);
        assert_eq!(confirmed.base_carrying_minor, 4000);
        assert_eq!(confirmed.cash_base_minor, 4000);
        assert_eq!(confirmed.realized_fx_minor, 0);
        let settled: (String, i64, i64) = sqlx::query_as(
            "SELECT status,outstanding_minor,version FROM finance_refund_obligations WHERE id='ref-rfout37'",
        )
        .fetch_one(&mut *retry_tx)
        .await
        .unwrap();
        assert_eq!(settled, ("settled".to_owned(), 0, 3));
        let deliveries: Vec<(String, String, i64)> = sqlx::query_as(
            "SELECT id,user_id,record_version FROM staff_notifications WHERE record_type='refund' AND record_id='ref-rfout37' AND message='Refund bank evidence matched: review the remaining obligation' ORDER BY user_id",
        )
        .fetch_all(&mut *retry_tx)
        .await
        .unwrap();
        assert_eq!(
            deliveries,
            vec![
                (
                    "rfout37-confirm-001-approver-1".to_owned(),
                    "approver-1".to_owned(),
                    3,
                ),
                (
                    "rfout37-confirm-001-maker-1".to_owned(),
                    "maker-1".to_owned(),
                    3,
                ),
            ]
        );
        retry_tx.commit().await.unwrap();
        let mut replay_tx = conn
            .begin_with("BEGIN ISOLATION LEVEL SERIALIZABLE")
            .await
            .unwrap();
        lock_finance_refund_command_sources(&mut replay_tx).await.unwrap();
        let replayed = confirm_refund_instruction(
            &mut replay_tx,
            &treasury,
            &facts,
            &ports,
            RefundConfirm {
                command: &key,
                instruction_id: "rins-rfout37",
                input: &input,
                now: 40,
            },
        )
        .await
        .unwrap();
        assert_eq!(replayed, confirmed);
        let receipt_count: i64 = sqlx::query_scalar(
            "SELECT count(*)::bigint FROM command_receipts WHERE command_id='rfout37-confirm-001' AND operation='finance.refund.confirm'",
        )
        .fetch_one(&mut *replay_tx)
        .await
        .unwrap();
        assert_eq!(receipt_count, 1);
        let audit_count: i64 = sqlx::query_scalar(
            "SELECT count(*)::bigint FROM audit_events WHERE command_id='rfout37-confirm-001'",
        )
        .fetch_one(&mut *replay_tx)
        .await
        .unwrap();
        assert_eq!(audit_count, 1);
        let outbox_count: i64 = sqlx::query_scalar(
            "SELECT count(*)::bigint FROM outbox_events WHERE command_id='rfout37-confirm-001' AND event_type='finance.refund.confirm'",
        )
        .fetch_one(&mut *replay_tx)
        .await
        .unwrap();
        assert_eq!(outbox_count, 1);
        let journal_count: i64 = sqlx::query_scalar(
            "SELECT count(*)::bigint FROM finance_journals WHERE source_type IN ('return_refund','return_refund_fx') AND source_id='rins-rfout37'",
        )
        .fetch_one(&mut *replay_tx)
        .await
        .unwrap();
        assert_eq!(journal_count, 1);
        let snapshot_count: i64 = sqlx::query_scalar(
            "SELECT count(*)::bigint FROM money_transaction_snapshots WHERE company_id='co' AND source_type='finance_payment' AND source_id='refund-payment-rfout37-confirm-001'",
        )
        .fetch_one(&mut *replay_tx)
        .await
        .unwrap();
        assert_eq!(snapshot_count, 1);
        let after_deliveries: Vec<(String, String, i64)> = sqlx::query_as(
            "SELECT id,user_id,record_version FROM staff_notifications WHERE record_type='refund' AND record_id='ref-rfout37' AND message='Refund bank evidence matched: review the remaining obligation' ORDER BY user_id",
        )
        .fetch_all(&mut *replay_tx)
        .await
        .unwrap();
        assert_eq!(after_deliveries, deliveries);
    })
    .await;
}

#[tokio::test]
async fn billing_refund_confirm_bank_guard_rollback_retry_replay_postgres_legs() {
    fixture::with_database(4, |pool| async move {
        seed(&pool).await;
        let input = RefundConfirmationInput {
            expected_version: 1,
            bank_transaction_id: "bank-rfbank37".to_owned(),
            bank_version: 1,
            period_id: "per-1".to_owned(),
            bank_reference: "BKREF-RFBANK37".to_owned(),
            evidence: "Statement line matched".to_owned(),
            attachment_set_ids: Vec::new(),
        };
        let key = CommandKey::new("rfbank37-confirm-001").unwrap();
        let ports = RefundCommandPorts::default();
        let treasury = refund_treasury();
        let facts = refund_treasury_facts();
        let mut conn = pool.raw().acquire().await.unwrap();
        let mut setup_tx = conn
            .begin_with("BEGIN ISOLATION LEVEL SERIALIZABLE")
            .await
            .unwrap();
        sqlx::raw_sql(
            "INSERT INTO finance_billing_corrections(id,company_id,billing_run_id,invoice_id,number,entry_date,period_id,input_json,result_json,source_hash,source_json,subtotal_minor,tax_minor,total_minor,credited_minor,refund_minor,status,prepared_by,reason,created_at,updated_at) VALUES ('corr-rfbank37','co','bill-1','inv-1','BC-RFBANK37','2026-06-15','per-1','{}','{}','corr-rfbank37-hash','{}',10000,0,10000,0,10000,'draft','maker-1','Bank confirmation fixture',1,1); \
             INSERT INTO finance_refund_obligations(id,company_id,branch_id,department_id,return_id,billing_correction_id,invoice_id,party_id,direction,currency,chart_id,balance_account_id,amount_minor,outstanding_minor,status,beneficiary_name,beneficiary_account,approval_reason,created_by,approved_by,approved_at,version,created_at,updated_at) VALUES ('ref-rfbank37','co',NULL,NULL,NULL,'corr-rfbank37','inv-1','cust-1','outgoing','THB','ch-1','acc-rec',4000,4000,'approved','Beneficiary','123-456','Verified beneficiary','maker-1','approver-1',2,2,1,1); \
             INSERT INTO finance_refund_instructions(id,obligation_id,company_id,amount_minor,planned_date,bank_account,cash_account_id,status,export_hash,export_command_id,exported_at,bank_reference,evidence,payment_id,bank_transaction_id,prepared_by,resolved_by,version,created_at,updated_at) VALUES ('rins-rfbank37','ref-rfbank37','co',4000,'2026-06-01','bank-acc-1','acc-def','exported','export-hash-rfbank37',NULL,NULL,NULL,NULL,NULL,NULL,'treasury-1',NULL,1,1,1); \
             INSERT INTO finance_bank_statements(id,company_id,bank_account,statement_number,statement_date,opening_minor,closing_minor,status,source_hash,version,imported_by,created_at) VALUES ('stmt-rfbank37','co','bank-acc-1','ST-RFBANK37','2026-06-02',0,-4000,'imported','stmt-hash-rfbank37',1,'treasury-1',1); \
             INSERT INTO finance_bank_transactions(id,statement_id,company_id,transaction_date,external_id,description,amount_minor,currency,match_status,matched_type,matched_id,version) VALUES ('bank-rfbank37','stmt-rfbank37','co','2026-06-02','ext-rfbank37-1','Refund payout',-4000,'THB','unmatched',NULL,NULL,1); \
             INSERT INTO company_fx_rates(id,company_id,currency,effective_date,currency_per_usd,confirmed_by,confirmed_at,note) VALUES('fx-rfbank37','co','THB','2026-01-01',36,'maker-1',1,'');",
        )
        .execute(&mut *setup_tx)
        .await
        .unwrap();
        setup_tx.commit().await.unwrap();
        sqlx::raw_sql(
            "CREATE FUNCTION refund_bank_guard_fault37() RETURNS trigger LANGUAGE plpgsql AS $$ BEGIN UPDATE finance_bank_transactions SET version=version+1 WHERE id='bank-rfbank37'; RETURN NEW; END; $$; \
             CREATE TRIGGER refund_bank_guard_fault37 AFTER INSERT ON money_transaction_snapshots FOR EACH ROW WHEN (NEW.source_type='finance_payment' AND NEW.source_id='refund-payment-rfbank37-confirm-001') EXECUTE FUNCTION refund_bank_guard_fault37();",
        )
        .execute(pool.raw())
        .await
        .unwrap();
        let mut fault_tx = conn
            .begin_with("BEGIN ISOLATION LEVEL SERIALIZABLE")
            .await
            .unwrap();
        lock_finance_refund_command_sources(&mut fault_tx).await.unwrap();
        let outcome = confirm_refund_instruction(
            &mut fault_tx,
            &treasury,
            &facts,
            &ports,
            RefundConfirm {
                command: &key,
                instruction_id: "rins-rfbank37",
                input: &input,
                now: 40,
            },
        )
        .await;
        assert_eq!(
            error_code(outcome.as_ref().unwrap_err()),
            "FINANCE_REFUND_COMMAND_UNAVAILABLE"
        );
        fault_tx.rollback().await.unwrap();
        sqlx::raw_sql(
            "DROP TRIGGER refund_bank_guard_fault37 ON money_transaction_snapshots; DROP FUNCTION refund_bank_guard_fault37();",
        )
        .execute(pool.raw())
        .await
        .unwrap();
        let instruction: (String, i64, Option<i64>, Option<i64>, Option<String>) = sqlx::query_as(
            "SELECT status,version,base_carrying_minor,cash_base_minor,payment_id FROM finance_refund_instructions WHERE id='rins-rfbank37'",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(
            instruction,
            ("exported".to_owned(), 1, None, None, None)
        );
        let bank: (String, i64, Option<String>) = sqlx::query_as(
            "SELECT match_status,version,matched_id FROM finance_bank_transactions WHERE id='bank-rfbank37'",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(bank, ("unmatched".to_owned(), 1, None));
        let obligation: (String, i64, i64, Option<i64>) = sqlx::query_as(
            "SELECT status,outstanding_minor,version,base_outstanding_minor FROM finance_refund_obligations WHERE id='ref-rfbank37'",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(obligation, ("approved".to_owned(), 4000, 2, None));
        let journals: i64 = sqlx::query_scalar(
            "SELECT count(*)::bigint FROM finance_journals WHERE source_type IN ('return_refund','return_refund_fx') AND source_id='rins-rfbank37'",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(journals, 0);
        let payment: i64 = sqlx::query_scalar(
            "SELECT count(*)::bigint FROM finance_payments WHERE id='refund-payment-rfbank37-confirm-001'",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(payment, 0);
        let snapshot: i64 = sqlx::query_scalar(
            "SELECT count(*)::bigint FROM money_transaction_snapshots WHERE company_id='co' AND source_type='finance_payment' AND source_id='refund-payment-rfbank37-confirm-001'",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(snapshot, 0);
        let receipt: i64 = sqlx::query_scalar(
            "SELECT count(*)::bigint FROM command_receipts WHERE command_id='rfbank37-confirm-001'",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(receipt, 0);
        let audit: i64 = sqlx::query_scalar(
            "SELECT count(*)::bigint FROM audit_events WHERE command_id='rfbank37-confirm-001'",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(audit, 0);
        let outbox: i64 = sqlx::query_scalar(
            "SELECT count(*)::bigint FROM outbox_events WHERE command_id='rfbank37-confirm-001'",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(outbox, 0);
        let notifications: i64 = sqlx::query_scalar(
            "SELECT count(*)::bigint FROM staff_notifications WHERE id LIKE 'rfbank37-confirm-001-%'",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(notifications, 0);
        let mut retry_tx = conn
            .begin_with("BEGIN ISOLATION LEVEL SERIALIZABLE")
            .await
            .unwrap();
        lock_finance_refund_command_sources(&mut retry_tx).await.unwrap();
        let confirmed = confirm_refund_instruction(
            &mut retry_tx,
            &treasury,
            &facts,
            &ports,
            RefundConfirm {
                command: &key,
                instruction_id: "rins-rfbank37",
                input: &input,
                now: 40,
            },
        )
        .await
        .unwrap();
        assert_eq!(confirmed.id, "rins-rfbank37");
        assert_eq!(confirmed.status, "confirmed");
        assert_eq!(confirmed.version, 2);
        assert_eq!(
            confirmed.payment_id,
            "refund-payment-rfbank37-confirm-001"
        );
        assert_eq!(confirmed.bank_transaction_id, "bank-rfbank37");
        assert_eq!(confirmed.fx_journal_id, None);
        assert_eq!(confirmed.base_carrying_minor, 4000);
        assert_eq!(confirmed.cash_base_minor, 4000);
        assert_eq!(confirmed.realized_fx_minor, 0);
        let settled: (String, i64, i64) = sqlx::query_as(
            "SELECT status,outstanding_minor,version FROM finance_refund_obligations WHERE id='ref-rfbank37'",
        )
        .fetch_one(&mut *retry_tx)
        .await
        .unwrap();
        assert_eq!(settled, ("settled".to_owned(), 0, 3));
        let deliveries: Vec<(String, String, i64)> = sqlx::query_as(
            "SELECT id,user_id,record_version FROM staff_notifications WHERE record_type='refund' AND record_id='ref-rfbank37' AND message='Refund bank evidence matched: review the remaining obligation' ORDER BY user_id",
        )
        .fetch_all(&mut *retry_tx)
        .await
        .unwrap();
        assert_eq!(
            deliveries,
            vec![
                (
                    "rfbank37-confirm-001-approver-1".to_owned(),
                    "approver-1".to_owned(),
                    3,
                ),
                (
                    "rfbank37-confirm-001-maker-1".to_owned(),
                    "maker-1".to_owned(),
                    3,
                ),
            ]
        );
        retry_tx.commit().await.unwrap();
        let mut replay_tx = conn
            .begin_with("BEGIN ISOLATION LEVEL SERIALIZABLE")
            .await
            .unwrap();
        lock_finance_refund_command_sources(&mut replay_tx).await.unwrap();
        let replayed = confirm_refund_instruction(
            &mut replay_tx,
            &treasury,
            &facts,
            &ports,
            RefundConfirm {
                command: &key,
                instruction_id: "rins-rfbank37",
                input: &input,
                now: 40,
            },
        )
        .await
        .unwrap();
        assert_eq!(replayed, confirmed);
        let receipt_count: i64 = sqlx::query_scalar(
            "SELECT count(*)::bigint FROM command_receipts WHERE command_id='rfbank37-confirm-001' AND operation='finance.refund.confirm'",
        )
        .fetch_one(&mut *replay_tx)
        .await
        .unwrap();
        assert_eq!(receipt_count, 1);
        let audit_count: i64 = sqlx::query_scalar(
            "SELECT count(*)::bigint FROM audit_events WHERE command_id='rfbank37-confirm-001'",
        )
        .fetch_one(&mut *replay_tx)
        .await
        .unwrap();
        assert_eq!(audit_count, 1);
        let outbox_count: i64 = sqlx::query_scalar(
            "SELECT count(*)::bigint FROM outbox_events WHERE command_id='rfbank37-confirm-001' AND event_type='finance.refund.confirm'",
        )
        .fetch_one(&mut *replay_tx)
        .await
        .unwrap();
        assert_eq!(outbox_count, 1);
        let journal_count: i64 = sqlx::query_scalar(
            "SELECT count(*)::bigint FROM finance_journals WHERE source_type IN ('return_refund','return_refund_fx') AND source_id='rins-rfbank37'",
        )
        .fetch_one(&mut *replay_tx)
        .await
        .unwrap();
        assert_eq!(journal_count, 1);
        let snapshot_count: i64 = sqlx::query_scalar(
            "SELECT count(*)::bigint FROM money_transaction_snapshots WHERE company_id='co' AND source_type='finance_payment' AND source_id='refund-payment-rfbank37-confirm-001'",
        )
        .fetch_one(&mut *replay_tx)
        .await
        .unwrap();
        assert_eq!(snapshot_count, 1);
        let after_deliveries: Vec<(String, String, i64)> = sqlx::query_as(
            "SELECT id,user_id,record_version FROM staff_notifications WHERE record_type='refund' AND record_id='ref-rfbank37' AND message='Refund bank evidence matched: review the remaining obligation' ORDER BY user_id",
        )
        .fetch_all(&mut *replay_tx)
        .await
        .unwrap();
        assert_eq!(after_deliveries, deliveries);
    })
    .await;
}

#[tokio::test]
async fn billing_refund_confirm_foreign_credit_guard_rollback_retry_replay_postgres_legs() {
    fixture::with_database(4, |pool| async move {
        seed(&pool).await;
        let input = RefundConfirmationInput {
            expected_version: 1,
            bank_transaction_id: "bank-rffx37".to_owned(),
            bank_version: 1,
            period_id: "per-1".to_owned(),
            bank_reference: "BKREF-RFFX37".to_owned(),
            evidence: "Statement line matched".to_owned(),
            attachment_set_ids: Vec::new(),
        };
        let key = CommandKey::new("rffx37-confirm-001").unwrap();
        let ports = RefundCommandPorts::default();
        let treasury = refund_treasury();
        let facts = refund_treasury_facts();
        let mut conn = pool.raw().acquire().await.unwrap();
        let mut setup_tx = conn
            .begin_with("BEGIN ISOLATION LEVEL SERIALIZABLE")
            .await
            .unwrap();
        sqlx::raw_sql(
            "INSERT INTO finance_accounts(id,chart_id,company_id,code,name,category,currency,control_kind,status,created_at,updated_at) VALUES \
             ('acc-ctrl37','ch-1','co','CTRL37','Refund control','liability','USD','payable','active',0,0), \
             ('acc-cash37','ch-1','co','CASH37','Refund cash','asset','USD','bank','active',0,0), \
             ('acc-trade37','ch-1','co','TRADE37','Refund trade','expense','USD','none','active',0,0), \
             ('acc-fxg37','ch-1','co','FXG37','Refund FX gain','other_income','THB','none','active',0,0), \
             ('acc-fxl37','ch-1','co','FXL37','Refund FX loss','other_expense','THB','none','active',0,0); \
             INSERT INTO finance_parties(id,company_id,kind,code,name,currency,created_at,updated_at) VALUES \
             ('cust-fx37','co','supplier','FX37','Foreign customer','USD',0,0); \
             INSERT INTO finance_journals(id,company_id,chart_id,period_id,journal_number,entry_date,currency,fx_rate_micros,source_type,source_id,status,created_by,posted_by,posted_at,created_at,updated_at) VALUES \
             ('jrn-credit37','co','ch-1','per-1','J-FX37','2026-06-01','USD',35000000,'commerce_return','ret-rffx37','posted','maker-1','maker-1',1,1,1); \
             INSERT INTO finance_journal_lines(id,journal_id,account_id,debit_minor,credit_minor,base_debit_minor,base_credit_minor,ordinal) VALUES \
             ('ln-credit37-1','jrn-credit37','acc-ctrl37',10000,0,350000,0,0), \
             ('ln-credit37-2','jrn-credit37','acc-trade37',0,10000,0,350000,1); \
             INSERT INTO organization_nodes(id,kind,slug,display_name,parent_id,company_id,branch_id,status,hierarchy_revision) VALUES('br-1','branch','br-1','Br-1','co','co',NULL,'active',1); \
             INSERT INTO commerce_warehouses(id,company_id,branch_id,code,name) VALUES('wh-rffx37','co','br-1','wh-rffx37','Synthetic refund handoff warehouse'); \
             INSERT INTO commerce_orders(id,company_id,branch_id,kind,number,party_id,warehouse_id,currency,order_date,due_date,state,subtotal_minor,tax_minor,created_by,created_at,updated_at) VALUES('ord-rffx37','co','br-1','purchase','ord-rffx37','cust-fx37','wh-rffx37','USD','2026-06-01','2026-06-02','fulfilled',10000,0,'maker-1',1,1); \
             INSERT INTO commerce_fulfillments(id,order_id,number,fulfillment_date,created_by,created_at,invoice_id) VALUES('ful-rffx37','ord-rffx37','ful-rffx37','2026-06-01','maker-1',1,'inv-1'); \
             INSERT INTO commerce_returns(id,company_id,branch_id,order_id,fulfillment_id,invoice_id,kind,number,return_date,reason,status,subtotal_minor,total_minor,credited_minor,refund_minor,base_credit_minor,base_credited_minor,base_refund_minor,credit_journal_id,requested_by,approved_by,created_at,updated_at) VALUES('ret-rffx37','co','br-1','ord-rffx37','ful-rffx37','inv-1','supplier_return','ret-rffx37','2026-06-01','Synthetic retained owner handoff','posted',10000,10000,0,10000,350000,0,350000,'jrn-credit37','maker-1','approver-1',1,1);",
        )
        .execute(&mut *setup_tx)
        .await
        .unwrap();
        sqlx::raw_sql(
            "INSERT INTO finance_refund_obligations(id,company_id,branch_id,department_id,return_id,billing_correction_id,invoice_id,party_id,direction,currency,chart_id,balance_account_id,amount_minor,outstanding_minor,base_amount_minor,base_outstanding_minor,source_credit_journal_id,status,beneficiary_name,beneficiary_account,approval_reason,created_by,approved_by,approved_at,version,created_at,updated_at) VALUES ('ref-rffx37','co','br-1',NULL,'ret-rffx37',NULL,'inv-1','cust-fx37','incoming','USD','ch-1','acc-ctrl37',10000,10000,350000,350000,'jrn-credit37','approved','Beneficiary','123-456','Verified beneficiary','maker-1','approver-1',2,2,1,1); \
             INSERT INTO finance_refund_instructions(id,obligation_id,company_id,amount_minor,planned_date,bank_account,cash_account_id,fx_gain_account_id,fx_loss_account_id,status,export_hash,export_command_id,exported_at,bank_reference,evidence,payment_id,bank_transaction_id,prepared_by,resolved_by,version,created_at,updated_at) VALUES ('rins-rffx37','ref-rffx37','co',4001,'2026-06-01','bank-acc-fx37','acc-cash37','acc-fxg37','acc-fxl37','exported','export-hash-rffx37',NULL,NULL,NULL,NULL,NULL,NULL,'treasury-1',NULL,1,1,1); \
             INSERT INTO finance_bank_statements(id,company_id,bank_account,statement_number,statement_date,opening_minor,closing_minor,status,source_hash,version,imported_by,created_at) VALUES ('stmt-rffx37','co','bank-acc-fx37','ST-RFFX37','2026-06-02',0,4001,'imported','stmt-hash-rffx37',1,'treasury-1',1); \
             INSERT INTO finance_bank_transactions(id,statement_id,company_id,transaction_date,external_id,description,amount_minor,currency,match_status,matched_type,matched_id,version) VALUES ('bank-rffx37','stmt-rffx37','co','2026-06-02','ext-rffx37-1','Refund receipt',4001,'USD','unmatched',NULL,NULL,1); \
             INSERT INTO company_fx_rates(id,company_id,currency,effective_date,currency_per_usd,confirmed_by,confirmed_at,note) VALUES('fx-rffx37-thb','co','THB','2026-01-01',36,'maker-1',1,'');",
        )
        .execute(&mut *setup_tx)
        .await
        .unwrap();
        setup_tx.commit().await.unwrap();
        sqlx::raw_sql(
            "CREATE FUNCTION refund_foreign_guard_fault37() RETURNS trigger LANGUAGE plpgsql AS $$ BEGIN UPDATE finance_refund_obligations SET base_outstanding_minor=base_outstanding_minor+1 WHERE id='ref-rffx37'; RETURN NEW; END; $$; \
             CREATE TRIGGER refund_foreign_guard_fault37 AFTER INSERT ON money_transaction_snapshots FOR EACH ROW WHEN (NEW.source_type='finance_payment' AND NEW.source_id='refund-payment-rffx37-confirm-001') EXECUTE FUNCTION refund_foreign_guard_fault37();",
        )
        .execute(pool.raw())
        .await
        .unwrap();
        let mut fault_tx = conn
            .begin_with("BEGIN ISOLATION LEVEL SERIALIZABLE")
            .await
            .unwrap();
        lock_finance_refund_command_sources(&mut fault_tx).await.unwrap();
        let outcome = confirm_refund_instruction(
            &mut fault_tx,
            &treasury,
            &facts,
            &ports,
            RefundConfirm {
                command: &key,
                instruction_id: "rins-rffx37",
                input: &input,
                now: 40,
            },
        )
        .await;
        assert_eq!(
            error_code(outcome.as_ref().unwrap_err()),
            "FINANCE_REFUND_COMMAND_UNAVAILABLE"
        );
        fault_tx.rollback().await.unwrap();
        sqlx::raw_sql(
            "DROP TRIGGER refund_foreign_guard_fault37 ON money_transaction_snapshots; DROP FUNCTION refund_foreign_guard_fault37();",
        )
        .execute(pool.raw())
        .await
        .unwrap();
        let instruction: (String, i64, Option<i64>, Option<i64>, Option<String>) = sqlx::query_as(
            "SELECT status,version,base_carrying_minor,cash_base_minor,payment_id FROM finance_refund_instructions WHERE id='rins-rffx37'",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(
            instruction,
            ("exported".to_owned(), 1, None, None, None)
        );
        let bank: (String, i64, Option<String>) = sqlx::query_as(
            "SELECT match_status,version,matched_id FROM finance_bank_transactions WHERE id='bank-rffx37'",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(bank, ("unmatched".to_owned(), 1, None));
        let obligation: (String, i64, i64, Option<i64>) = sqlx::query_as(
            "SELECT status,outstanding_minor,version,base_outstanding_minor FROM finance_refund_obligations WHERE id='ref-rffx37'",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(obligation, ("approved".to_owned(), 10000, 2, Some(350000)));
        let journals: i64 = sqlx::query_scalar(
            "SELECT count(*)::bigint FROM finance_journals WHERE source_type IN ('return_refund','return_refund_fx') AND source_id='rins-rffx37'",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(journals, 0);
        let payment: i64 = sqlx::query_scalar(
            "SELECT count(*)::bigint FROM finance_payments WHERE id='refund-payment-rffx37-confirm-001'",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(payment, 0);
        let snapshot: i64 = sqlx::query_scalar(
            "SELECT count(*)::bigint FROM money_transaction_snapshots WHERE company_id='co' AND source_type='finance_payment' AND source_id='refund-payment-rffx37-confirm-001'",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(snapshot, 0);
        let receipt: i64 = sqlx::query_scalar(
            "SELECT count(*)::bigint FROM command_receipts WHERE command_id='rffx37-confirm-001'",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(receipt, 0);
        let audit: i64 = sqlx::query_scalar(
            "SELECT count(*)::bigint FROM audit_events WHERE command_id='rffx37-confirm-001'",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(audit, 0);
        let outbox: i64 = sqlx::query_scalar(
            "SELECT count(*)::bigint FROM outbox_events WHERE command_id='rffx37-confirm-001'",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(outbox, 0);
        let notifications: i64 = sqlx::query_scalar(
            "SELECT count(*)::bigint FROM staff_notifications WHERE id LIKE 'rffx37-confirm-001-%'",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(notifications, 0);
        let mut retry_tx = conn
            .begin_with("BEGIN ISOLATION LEVEL SERIALIZABLE")
            .await
            .unwrap();
        lock_finance_refund_command_sources(&mut retry_tx).await.unwrap();
        let confirmed = confirm_refund_instruction(
            &mut retry_tx,
            &treasury,
            &facts,
            &ports,
            RefundConfirm {
                command: &key,
                instruction_id: "rins-rffx37",
                input: &input,
                now: 40,
            },
        )
        .await
        .unwrap();
        assert_eq!(confirmed.id, "rins-rffx37");
        assert_eq!(confirmed.status, "confirmed");
        assert_eq!(confirmed.version, 2);
        assert_eq!(
            confirmed.payment_id,
            "refund-payment-rffx37-confirm-001"
        );
        assert_eq!(confirmed.bank_transaction_id, "bank-rffx37");
        assert!(confirmed.fx_journal_id.is_some());
        assert_eq!(confirmed.base_carrying_minor, 140035);
        assert_eq!(confirmed.cash_base_minor, 144036);
        assert_eq!(confirmed.realized_fx_minor, 4001);
        let remaining: (String, i64, i64, Option<i64>) = sqlx::query_as(
            "SELECT status,outstanding_minor,version,base_outstanding_minor FROM finance_refund_obligations WHERE id='ref-rffx37'",
        )
        .fetch_one(&mut *retry_tx)
        .await
        .unwrap();
        assert_eq!(
            remaining,
            ("approved".to_owned(), 5999, 3, Some(209965))
        );
        let deliveries: Vec<(String, String, i64)> = sqlx::query_as(
            "SELECT id,user_id,record_version FROM staff_notifications WHERE record_type='refund' AND record_id='ref-rffx37' AND message='Refund bank evidence matched: review the remaining obligation' ORDER BY user_id",
        )
        .fetch_all(&mut *retry_tx)
        .await
        .unwrap();
        assert_eq!(
            deliveries,
            vec![
                (
                    "rffx37-confirm-001-approver-1".to_owned(),
                    "approver-1".to_owned(),
                    3,
                ),
                (
                    "rffx37-confirm-001-maker-1".to_owned(),
                    "maker-1".to_owned(),
                    3,
                ),
            ]
        );
        retry_tx.commit().await.unwrap();
        let mut replay_tx = conn
            .begin_with("BEGIN ISOLATION LEVEL SERIALIZABLE")
            .await
            .unwrap();
        lock_finance_refund_command_sources(&mut replay_tx).await.unwrap();
        let replayed = confirm_refund_instruction(
            &mut replay_tx,
            &treasury,
            &facts,
            &ports,
            RefundConfirm {
                command: &key,
                instruction_id: "rins-rffx37",
                input: &input,
                now: 40,
            },
        )
        .await
        .unwrap();
        assert_eq!(replayed, confirmed);
        let receipt_count: i64 = sqlx::query_scalar(
            "SELECT count(*)::bigint FROM command_receipts WHERE command_id='rffx37-confirm-001' AND operation='finance.refund.confirm'",
        )
        .fetch_one(&mut *replay_tx)
        .await
        .unwrap();
        assert_eq!(receipt_count, 1);
        let audit_count: i64 = sqlx::query_scalar(
            "SELECT count(*)::bigint FROM audit_events WHERE command_id='rffx37-confirm-001'",
        )
        .fetch_one(&mut *replay_tx)
        .await
        .unwrap();
        assert_eq!(audit_count, 1);
        let outbox_count: i64 = sqlx::query_scalar(
            "SELECT count(*)::bigint FROM outbox_events WHERE command_id='rffx37-confirm-001' AND event_type='finance.refund.confirm'",
        )
        .fetch_one(&mut *replay_tx)
        .await
        .unwrap();
        assert_eq!(outbox_count, 1);
        let journal_count: i64 = sqlx::query_scalar(
            "SELECT count(*)::bigint FROM finance_journals WHERE source_type IN ('return_refund','return_refund_fx') AND source_id='rins-rffx37'",
        )
        .fetch_one(&mut *replay_tx)
        .await
        .unwrap();
        assert_eq!(journal_count, 2);
        let payment_count: i64 = sqlx::query_scalar(
            "SELECT count(*)::bigint FROM finance_payments WHERE id='refund-payment-rffx37-confirm-001'",
        )
        .fetch_one(&mut *replay_tx)
        .await
        .unwrap();
        assert_eq!(payment_count, 1);
        let snapshot_count: i64 = sqlx::query_scalar(
            "SELECT count(*)::bigint FROM money_transaction_snapshots WHERE company_id='co' AND source_type='finance_payment' AND source_id='refund-payment-rffx37-confirm-001'",
        )
        .fetch_one(&mut *replay_tx)
        .await
        .unwrap();
        assert_eq!(snapshot_count, 1);
        let after_deliveries: Vec<(String, String, i64)> = sqlx::query_as(
            "SELECT id,user_id,record_version FROM staff_notifications WHERE record_type='refund' AND record_id='ref-rffx37' AND message='Refund bank evidence matched: review the remaining obligation' ORDER BY user_id",
        )
        .fetch_all(&mut *replay_tx)
        .await
        .unwrap();
        assert_eq!(after_deliveries, deliveries);
    })
    .await;
}

#[tokio::test]
async fn billing_refund_confirm_pooled_partial_export_recover_rollback_retry_replay_postgres_legs() {
    fixture::with_database(4, |pool| async move {
        seed(&pool).await;
        let input = RefundConfirmationInput {
            expected_version: 2,
            bank_transaction_id: "bank-rfpool37".to_owned(),
            bank_version: 1,
            period_id: "per-1".to_owned(),
            bank_reference: "BKREF-RFPOOL37".to_owned(),
            evidence: "Statement line matched".to_owned(),
            attachment_set_ids: Vec::new(),
        };
        let key = CommandKey::new("rfpool37-confirm-001").unwrap();
        let export_key = CommandKey::new("rfpool37-export-001").unwrap();
        let ports = RefundCommandPorts::default();
        let treasury = refund_treasury();
        let facts = refund_treasury_facts();
        let mut conn = pool.raw().acquire().await.unwrap();
        let mut setup_tx = conn
            .begin_with("BEGIN ISOLATION LEVEL SERIALIZABLE")
            .await
            .unwrap();
        sqlx::raw_sql(
            "INSERT INTO finance_accounts(id,chart_id,company_id,code,name,category,currency,control_kind,status,created_at,updated_at) VALUES ('acc-ctrlpool37','ch-1','co','CTRLPOOL37','Refund control','liability','THB','payable','active',0,0); \
             INSERT INTO finance_billing_corrections(id,company_id,billing_run_id,invoice_id,number,entry_date,period_id,input_json,result_json,source_hash,source_json,subtotal_minor,tax_minor,total_minor,credited_minor,refund_minor,status,prepared_by,reason,created_at,updated_at) VALUES ('corr-rfpool37','co','bill-1','inv-1','BC-RFPOOL37','2026-06-15','per-1','{}','{}','corr-rfpool37-hash','{}',10000,0,10000,0,10000,'draft','maker-1','Bank confirmation fixture',1,1); \
             INSERT INTO finance_refund_obligations(id,company_id,branch_id,department_id,return_id,billing_correction_id,invoice_id,party_id,direction,currency,chart_id,balance_account_id,amount_minor,outstanding_minor,status,beneficiary_name,beneficiary_account,approval_reason,created_by,approved_by,approved_at,version,created_at,updated_at) VALUES ('ref-rfpool37','co',NULL,NULL,NULL,'corr-rfpool37','inv-1','cust-1','incoming','THB','ch-1','acc-ctrlpool37',10000,10000,'approved','Beneficiary','123-456','Verified beneficiary','maker-1','approver-1',2,2,1,1); \
             INSERT INTO finance_refund_instructions(id,obligation_id,company_id,amount_minor,planned_date,bank_account,cash_account_id,status,export_hash,export_command_id,exported_at,bank_reference,evidence,payment_id,bank_transaction_id,prepared_by,resolved_by,version,created_at,updated_at) VALUES ('rins-rfpool37','ref-rfpool37','co',4001,'2026-06-01','bank-acc-1','acc-def','prepared',NULL,NULL,NULL,NULL,NULL,NULL,NULL,'treasury-1',NULL,1,1,1); \
             INSERT INTO finance_bank_statements(id,company_id,bank_account,statement_number,statement_date,opening_minor,closing_minor,status,source_hash,version,imported_by,created_at) VALUES ('stmt-rfpool37','co','bank-acc-1','ST-RFPOOL37','2026-06-02',0,4001,'imported','stmt-hash-rfpool37',1,'treasury-1',1); \
             INSERT INTO finance_bank_transactions(id,statement_id,company_id,transaction_date,external_id,description,amount_minor,currency,match_status,matched_type,matched_id,version) VALUES ('bank-rfpool37','stmt-rfpool37','co','2026-06-02','ext-rfpool37-1','Refund receipt',4001,'THB','unmatched',NULL,NULL,1); \
             INSERT INTO company_fx_rates(id,company_id,currency,effective_date,currency_per_usd,confirmed_by,confirmed_at,note) VALUES('fx-rfpool37','co','THB','2026-01-01',36,'maker-1',1,'');",
        )
        .execute(&mut *setup_tx)
        .await
        .unwrap();
        setup_tx.commit().await.unwrap();
        let mut export_tx = conn
            .begin_with("BEGIN ISOLATION LEVEL SERIALIZABLE")
            .await
            .unwrap();
        lock_finance_refund_command_sources(&mut export_tx).await.unwrap();
        let exported = export_refund_instructions(
            &mut export_tx,
            &treasury,
            &facts,
            &export_key,
            &RefundExportInput {
                instructions: vec![RefundExportItemInput {
                    id: "rins-rfpool37".to_owned(),
                    expected_version: 1,
                }],
            },
            40,
        )
        .await
        .unwrap();
        assert_eq!(exported.rows, 1);
        assert!(exported.confirmation_required);
        assert!(!exported.content.is_empty());
        export_tx.commit().await.unwrap();
        sqlx::raw_sql(
            "CREATE FUNCTION refund_pool_outbox_fault37() RETURNS trigger LANGUAGE plpgsql AS $$ BEGIN RAISE EXCEPTION 'REFUND_CONFIRM_LATE_OUTBOX' USING ERRCODE='23514'; END; $$; \
             CREATE TRIGGER refund_pool_outbox_fault37 AFTER INSERT ON outbox_events FOR EACH ROW WHEN (NEW.event_type='finance.refund.confirm') EXECUTE FUNCTION refund_pool_outbox_fault37();",
        )
        .execute(pool.raw())
        .await
        .unwrap();
        let mut fault_tx = conn
            .begin_with("BEGIN ISOLATION LEVEL SERIALIZABLE")
            .await
            .unwrap();
        lock_finance_refund_command_sources(&mut fault_tx).await.unwrap();
        let outcome = confirm_refund_instruction(
            &mut fault_tx,
            &treasury,
            &facts,
            &ports,
            RefundConfirm {
                command: &key,
                instruction_id: "rins-rfpool37",
                input: &input,
                now: 40,
            },
        )
        .await;
        assert!(outcome.is_err());
        fault_tx.rollback().await.unwrap();
        sqlx::raw_sql(
            "DROP TRIGGER refund_pool_outbox_fault37 ON outbox_events; DROP FUNCTION refund_pool_outbox_fault37();",
        )
        .execute(pool.raw())
        .await
        .unwrap();
        let instruction: (String, i64, Option<i64>, Option<i64>, Option<String>) = sqlx::query_as(
            "SELECT status,version,base_carrying_minor,cash_base_minor,payment_id FROM finance_refund_instructions WHERE id='rins-rfpool37'",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(instruction, ("exported".to_owned(), 2, None, None, None));
        let bank: (String, i64, Option<String>) = sqlx::query_as(
            "SELECT match_status,version,matched_id FROM finance_bank_transactions WHERE id='bank-rfpool37'",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(bank, ("unmatched".to_owned(), 1, None));
        let obligation: (String, i64, i64, Option<i64>) = sqlx::query_as(
            "SELECT status,outstanding_minor,version,base_outstanding_minor FROM finance_refund_obligations WHERE id='ref-rfpool37'",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(obligation, ("approved".to_owned(), 10000, 2, None));
        let journals: i64 = sqlx::query_scalar(
            "SELECT count(*)::bigint FROM finance_journals WHERE source_type IN ('return_refund','return_refund_fx') AND source_id='rins-rfpool37'",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(journals, 0);
        let payment: i64 = sqlx::query_scalar(
            "SELECT count(*)::bigint FROM finance_payments WHERE id='refund-payment-rfpool37-confirm-001'",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(payment, 0);
        let snapshot: i64 = sqlx::query_scalar(
            "SELECT count(*)::bigint FROM money_transaction_snapshots WHERE company_id='co' AND source_type='finance_payment' AND source_id='refund-payment-rfpool37-confirm-001'",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(snapshot, 0);
        let receipt: i64 = sqlx::query_scalar(
            "SELECT count(*)::bigint FROM command_receipts WHERE command_id='rfpool37-confirm-001'",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(receipt, 0);
        let audit: i64 = sqlx::query_scalar(
            "SELECT count(*)::bigint FROM audit_events WHERE command_id='rfpool37-confirm-001'",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(audit, 0);
        let outbox: i64 = sqlx::query_scalar(
            "SELECT count(*)::bigint FROM outbox_events WHERE command_id='rfpool37-confirm-001'",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(outbox, 0);
        let notifications: i64 = sqlx::query_scalar(
            "SELECT count(*)::bigint FROM staff_notifications WHERE id LIKE 'rfpool37-confirm-001-%'",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(notifications, 0);
        let mut retry_tx = conn
            .begin_with("BEGIN ISOLATION LEVEL SERIALIZABLE")
            .await
            .unwrap();
        lock_finance_refund_command_sources(&mut retry_tx).await.unwrap();
        let confirmed = confirm_refund_instruction(
            &mut retry_tx,
            &treasury,
            &facts,
            &ports,
            RefundConfirm {
                command: &key,
                instruction_id: "rins-rfpool37",
                input: &input,
                now: 40,
            },
        )
        .await
        .unwrap();
        assert_eq!(confirmed.id, "rins-rfpool37");
        assert_eq!(confirmed.status, "confirmed");
        assert_eq!(confirmed.version, 3);
        assert_eq!(
            confirmed.payment_id,
            "refund-payment-rfpool37-confirm-001"
        );
        assert_eq!(confirmed.bank_transaction_id, "bank-rfpool37");
        assert_eq!(confirmed.fx_journal_id, None);
        assert_eq!(confirmed.base_carrying_minor, 4001);
        assert_eq!(confirmed.cash_base_minor, 4001);
        assert_eq!(confirmed.realized_fx_minor, 0);
        let remaining: (String, i64, i64, Option<i64>) = sqlx::query_as(
            "SELECT status,outstanding_minor,version,base_outstanding_minor FROM finance_refund_obligations WHERE id='ref-rfpool37'",
        )
        .fetch_one(&mut *retry_tx)
        .await
        .unwrap();
        assert_eq!(
            remaining,
            ("approved".to_owned(), 5999, 3, Some(5999))
        );
        let deliveries: Vec<(String, String, i64)> = sqlx::query_as(
            "SELECT id,user_id,record_version FROM staff_notifications WHERE record_type='refund' AND record_id='ref-rfpool37' AND message='Refund bank evidence matched: review the remaining obligation' ORDER BY user_id",
        )
        .fetch_all(&mut *retry_tx)
        .await
        .unwrap();
        assert_eq!(
            deliveries,
            vec![
                (
                    "rfpool37-confirm-001-approver-1".to_owned(),
                    "approver-1".to_owned(),
                    3,
                ),
                (
                    "rfpool37-confirm-001-maker-1".to_owned(),
                    "maker-1".to_owned(),
                    3,
                ),
            ]
        );
        retry_tx.commit().await.unwrap();
        let mut replay_tx = conn
            .begin_with("BEGIN ISOLATION LEVEL SERIALIZABLE")
            .await
            .unwrap();
        lock_finance_refund_command_sources(&mut replay_tx).await.unwrap();
        let replayed = confirm_refund_instruction(
            &mut replay_tx,
            &treasury,
            &facts,
            &ports,
            RefundConfirm {
                command: &key,
                instruction_id: "rins-rfpool37",
                input: &input,
                now: 40,
            },
        )
        .await
        .unwrap();
        assert_eq!(replayed, confirmed);
        let receipt_count: i64 = sqlx::query_scalar(
            "SELECT count(*)::bigint FROM command_receipts WHERE command_id='rfpool37-confirm-001' AND operation='finance.refund.confirm'",
        )
        .fetch_one(&mut *replay_tx)
        .await
        .unwrap();
        assert_eq!(receipt_count, 1);
        let audit_count: i64 = sqlx::query_scalar(
            "SELECT count(*)::bigint FROM audit_events WHERE command_id='rfpool37-confirm-001'",
        )
        .fetch_one(&mut *replay_tx)
        .await
        .unwrap();
        assert_eq!(audit_count, 1);
        let outbox_count: i64 = sqlx::query_scalar(
            "SELECT count(*)::bigint FROM outbox_events WHERE command_id='rfpool37-confirm-001' AND event_type='finance.refund.confirm'",
        )
        .fetch_one(&mut *replay_tx)
        .await
        .unwrap();
        assert_eq!(outbox_count, 1);
        let journal_count: i64 = sqlx::query_scalar(
            "SELECT count(*)::bigint FROM finance_journals WHERE source_type IN ('return_refund','return_refund_fx') AND source_id='rins-rfpool37'",
        )
        .fetch_one(&mut *replay_tx)
        .await
        .unwrap();
        assert_eq!(journal_count, 1);
        let snapshot_count: i64 = sqlx::query_scalar(
            "SELECT count(*)::bigint FROM money_transaction_snapshots WHERE company_id='co' AND source_type='finance_payment' AND source_id='refund-payment-rfpool37-confirm-001'",
        )
        .fetch_one(&mut *replay_tx)
        .await
        .unwrap();
        assert_eq!(snapshot_count, 1);
        let after_deliveries: Vec<(String, String, i64)> = sqlx::query_as(
            "SELECT id,user_id,record_version FROM staff_notifications WHERE record_type='refund' AND record_id='ref-rfpool37' AND message='Refund bank evidence matched: review the remaining obligation' ORDER BY user_id",
        )
        .fetch_all(&mut *replay_tx)
        .await
        .unwrap();
        assert_eq!(after_deliveries, deliveries);
        drop(replay_tx);
        let result_json: Option<String> = sqlx::query_scalar(
            "SELECT result_json::text FROM command_receipts WHERE command_id='rfpool37-export-001'",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        let recovered: serde_json::Value =
            serde_json::from_str(&result_json.unwrap()).unwrap();
        assert_eq!(
            recovered["content"].as_str(),
            Some(exported.content.as_str())
        );
        assert_eq!(
            recovered["sha256"].as_str(),
            Some(exported.sha256.as_str())
        );
    })
    .await;
}

#[tokio::test]
async fn billing_refund_confirm_pooled_partial_bank_export_recover_rollback_retry_replay_postgres_legs() {
    fixture::with_database(4, |pool| async move {
        seed(&pool).await;
        let input = RefundConfirmationInput {
            expected_version: 2,
            bank_transaction_id: "bank-rfpoolb37".to_owned(),
            bank_version: 1,
            period_id: "per-1".to_owned(),
            bank_reference: "BKREF-RFPOOLB37".to_owned(),
            evidence: "Statement line matched".to_owned(),
            attachment_set_ids: Vec::new(),
        };
        let key = CommandKey::new("rfpoolb37-confirm-001").unwrap();
        let export_key = CommandKey::new("rfpoolb37-export-001").unwrap();
        let ports = RefundCommandPorts::default();
        let treasury = refund_treasury();
        let facts = refund_treasury_facts();
        let mut conn = pool.raw().acquire().await.unwrap();
        let mut setup_tx = conn
            .begin_with("BEGIN ISOLATION LEVEL SERIALIZABLE")
            .await
            .unwrap();
        sqlx::raw_sql(
            "INSERT INTO finance_accounts(id,chart_id,company_id,code,name,category,currency,control_kind,status,created_at,updated_at) VALUES ('acc-ctrlpoolb37','ch-1','co','CTRLPOOLB37','Refund control','liability','THB','payable','active',0,0); \
             INSERT INTO finance_billing_corrections(id,company_id,billing_run_id,invoice_id,number,entry_date,period_id,input_json,result_json,source_hash,source_json,subtotal_minor,tax_minor,total_minor,credited_minor,refund_minor,status,prepared_by,reason,created_at,updated_at) VALUES ('corr-rfpoolb37','co','bill-1','inv-1','BC-RFPOOLB37','2026-06-15','per-1','{}','{}','corr-rfpoolb37-hash','{}',10000,0,10000,0,10000,'draft','maker-1','Bank confirmation fixture',1,1); \
             INSERT INTO finance_refund_obligations(id,company_id,branch_id,department_id,return_id,billing_correction_id,invoice_id,party_id,direction,currency,chart_id,balance_account_id,amount_minor,outstanding_minor,status,beneficiary_name,beneficiary_account,approval_reason,created_by,approved_by,approved_at,version,created_at,updated_at) VALUES ('ref-rfpoolb37','co',NULL,NULL,NULL,'corr-rfpoolb37','inv-1','cust-1','incoming','THB','ch-1','acc-ctrlpoolb37',10000,10000,'approved','Beneficiary','123-456','Verified beneficiary','maker-1','approver-1',2,2,1,1); \
             INSERT INTO finance_refund_instructions(id,obligation_id,company_id,amount_minor,planned_date,bank_account,cash_account_id,status,export_hash,export_command_id,exported_at,bank_reference,evidence,payment_id,bank_transaction_id,prepared_by,resolved_by,version,created_at,updated_at) VALUES ('rins-rfpoolb37','ref-rfpoolb37','co',4001,'2026-06-01','bank-acc-1','acc-def','prepared',NULL,NULL,NULL,NULL,NULL,NULL,NULL,'treasury-1',NULL,1,1,1); \
             INSERT INTO finance_bank_statements(id,company_id,bank_account,statement_number,statement_date,opening_minor,closing_minor,status,source_hash,version,imported_by,created_at) VALUES ('stmt-rfpoolb37','co','bank-acc-1','ST-RFPOOLB37','2026-06-02',0,4001,'imported','stmt-hash-rfpoolb37',1,'treasury-1',1); \
             INSERT INTO finance_bank_transactions(id,statement_id,company_id,transaction_date,external_id,description,amount_minor,currency,match_status,matched_type,matched_id,version) VALUES ('bank-rfpoolb37','stmt-rfpoolb37','co','2026-06-02','ext-rfpoolb37-1','Refund receipt',4001,'THB','unmatched',NULL,NULL,1); \
             INSERT INTO company_fx_rates(id,company_id,currency,effective_date,currency_per_usd,confirmed_by,confirmed_at,note) VALUES('fx-rfpoolb37','co','THB','2026-01-01',36,'maker-1',1,'');",
        )
        .execute(&mut *setup_tx)
        .await
        .unwrap();
        setup_tx.commit().await.unwrap();
        let mut export_tx = conn
            .begin_with("BEGIN ISOLATION LEVEL SERIALIZABLE")
            .await
            .unwrap();
        lock_finance_refund_command_sources(&mut export_tx).await.unwrap();
        let exported = export_refund_instructions(
            &mut export_tx,
            &treasury,
            &facts,
            &export_key,
            &RefundExportInput {
                instructions: vec![RefundExportItemInput {
                    id: "rins-rfpoolb37".to_owned(),
                    expected_version: 1,
                }],
            },
            40,
        )
        .await
        .unwrap();
        assert_eq!(exported.rows, 1);
        assert!(exported.confirmation_required);
        assert!(!exported.content.is_empty());
        export_tx.commit().await.unwrap();
        sqlx::raw_sql(
            "CREATE FUNCTION refund_pool_bank_guard_fault37() RETURNS trigger LANGUAGE plpgsql AS $$ BEGIN UPDATE finance_bank_transactions SET version=version+1 WHERE id='bank-rfpoolb37'; RETURN NEW; END; $$; \
             CREATE TRIGGER refund_pool_bank_guard_fault37 AFTER INSERT ON money_transaction_snapshots FOR EACH ROW WHEN (NEW.source_type='finance_payment' AND NEW.source_id='refund-payment-rfpoolb37-confirm-001') EXECUTE FUNCTION refund_pool_bank_guard_fault37();",
        )
        .execute(pool.raw())
        .await
        .unwrap();
        let mut fault_tx = conn
            .begin_with("BEGIN ISOLATION LEVEL SERIALIZABLE")
            .await
            .unwrap();
        lock_finance_refund_command_sources(&mut fault_tx).await.unwrap();
        let outcome = confirm_refund_instruction(
            &mut fault_tx,
            &treasury,
            &facts,
            &ports,
            RefundConfirm {
                command: &key,
                instruction_id: "rins-rfpoolb37",
                input: &input,
                now: 40,
            },
        )
        .await;
        assert_eq!(
            error_code(outcome.as_ref().unwrap_err()),
            "FINANCE_REFUND_COMMAND_UNAVAILABLE"
        );
        fault_tx.rollback().await.unwrap();
        sqlx::raw_sql(
            "DROP TRIGGER refund_pool_bank_guard_fault37 ON money_transaction_snapshots; DROP FUNCTION refund_pool_bank_guard_fault37();",
        )
        .execute(pool.raw())
        .await
        .unwrap();
        let instruction: (String, i64, Option<i64>, Option<i64>, Option<String>) = sqlx::query_as(
            "SELECT status,version,base_carrying_minor,cash_base_minor,payment_id FROM finance_refund_instructions WHERE id='rins-rfpoolb37'",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(instruction, ("exported".to_owned(), 2, None, None, None));
        let bank: (String, i64, Option<String>) = sqlx::query_as(
            "SELECT match_status,version,matched_id FROM finance_bank_transactions WHERE id='bank-rfpoolb37'",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(bank, ("unmatched".to_owned(), 1, None));
        let obligation: (String, i64, i64, Option<i64>) = sqlx::query_as(
            "SELECT status,outstanding_minor,version,base_outstanding_minor FROM finance_refund_obligations WHERE id='ref-rfpoolb37'",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(obligation, ("approved".to_owned(), 10000, 2, None));
        let journals: i64 = sqlx::query_scalar(
            "SELECT count(*)::bigint FROM finance_journals WHERE source_type IN ('return_refund','return_refund_fx') AND source_id='rins-rfpoolb37'",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(journals, 0);
        let payment: i64 = sqlx::query_scalar(
            "SELECT count(*)::bigint FROM finance_payments WHERE id='refund-payment-rfpoolb37-confirm-001'",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(payment, 0);
        let snapshot: i64 = sqlx::query_scalar(
            "SELECT count(*)::bigint FROM money_transaction_snapshots WHERE company_id='co' AND source_type='finance_payment' AND source_id='refund-payment-rfpoolb37-confirm-001'",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(snapshot, 0);
        let receipt: i64 = sqlx::query_scalar(
            "SELECT count(*)::bigint FROM command_receipts WHERE command_id='rfpoolb37-confirm-001'",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(receipt, 0);
        let audit: i64 = sqlx::query_scalar(
            "SELECT count(*)::bigint FROM audit_events WHERE command_id='rfpoolb37-confirm-001'",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(audit, 0);
        let outbox: i64 = sqlx::query_scalar(
            "SELECT count(*)::bigint FROM outbox_events WHERE command_id='rfpoolb37-confirm-001'",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(outbox, 0);
        let notifications: i64 = sqlx::query_scalar(
            "SELECT count(*)::bigint FROM staff_notifications WHERE id LIKE 'rfpoolb37-confirm-001-%'",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(notifications, 0);
        let mut retry_tx = conn
            .begin_with("BEGIN ISOLATION LEVEL SERIALIZABLE")
            .await
            .unwrap();
        lock_finance_refund_command_sources(&mut retry_tx).await.unwrap();
        let confirmed = confirm_refund_instruction(
            &mut retry_tx,
            &treasury,
            &facts,
            &ports,
            RefundConfirm {
                command: &key,
                instruction_id: "rins-rfpoolb37",
                input: &input,
                now: 40,
            },
        )
        .await
        .unwrap();
        assert_eq!(confirmed.id, "rins-rfpoolb37");
        assert_eq!(confirmed.status, "confirmed");
        assert_eq!(confirmed.version, 3);
        assert_eq!(
            confirmed.payment_id,
            "refund-payment-rfpoolb37-confirm-001"
        );
        assert_eq!(confirmed.bank_transaction_id, "bank-rfpoolb37");
        assert_eq!(confirmed.fx_journal_id, None);
        assert_eq!(confirmed.base_carrying_minor, 4001);
        assert_eq!(confirmed.cash_base_minor, 4001);
        assert_eq!(confirmed.realized_fx_minor, 0);
        let remaining: (String, i64, i64, Option<i64>) = sqlx::query_as(
            "SELECT status,outstanding_minor,version,base_outstanding_minor FROM finance_refund_obligations WHERE id='ref-rfpoolb37'",
        )
        .fetch_one(&mut *retry_tx)
        .await
        .unwrap();
        assert_eq!(
            remaining,
            ("approved".to_owned(), 5999, 3, Some(5999))
        );
        let deliveries: Vec<(String, String, i64)> = sqlx::query_as(
            "SELECT id,user_id,record_version FROM staff_notifications WHERE record_type='refund' AND record_id='ref-rfpoolb37' AND message='Refund bank evidence matched: review the remaining obligation' ORDER BY user_id",
        )
        .fetch_all(&mut *retry_tx)
        .await
        .unwrap();
        assert_eq!(
            deliveries,
            vec![
                (
                    "rfpoolb37-confirm-001-approver-1".to_owned(),
                    "approver-1".to_owned(),
                    3,
                ),
                (
                    "rfpoolb37-confirm-001-maker-1".to_owned(),
                    "maker-1".to_owned(),
                    3,
                ),
            ]
        );
        retry_tx.commit().await.unwrap();
        let mut replay_tx = conn
            .begin_with("BEGIN ISOLATION LEVEL SERIALIZABLE")
            .await
            .unwrap();
        lock_finance_refund_command_sources(&mut replay_tx).await.unwrap();
        let replayed = confirm_refund_instruction(
            &mut replay_tx,
            &treasury,
            &facts,
            &ports,
            RefundConfirm {
                command: &key,
                instruction_id: "rins-rfpoolb37",
                input: &input,
                now: 40,
            },
        )
        .await
        .unwrap();
        assert_eq!(replayed, confirmed);
        let receipt_count: i64 = sqlx::query_scalar(
            "SELECT count(*)::bigint FROM command_receipts WHERE command_id='rfpoolb37-confirm-001' AND operation='finance.refund.confirm'",
        )
        .fetch_one(&mut *replay_tx)
        .await
        .unwrap();
        assert_eq!(receipt_count, 1);
        let audit_count: i64 = sqlx::query_scalar(
            "SELECT count(*)::bigint FROM audit_events WHERE command_id='rfpoolb37-confirm-001'",
        )
        .fetch_one(&mut *replay_tx)
        .await
        .unwrap();
        assert_eq!(audit_count, 1);
        let outbox_count: i64 = sqlx::query_scalar(
            "SELECT count(*)::bigint FROM outbox_events WHERE command_id='rfpoolb37-confirm-001' AND event_type='finance.refund.confirm'",
        )
        .fetch_one(&mut *replay_tx)
        .await
        .unwrap();
        assert_eq!(outbox_count, 1);
        let journal_count: i64 = sqlx::query_scalar(
            "SELECT count(*)::bigint FROM finance_journals WHERE source_type IN ('return_refund','return_refund_fx') AND source_id='rins-rfpoolb37'",
        )
        .fetch_one(&mut *replay_tx)
        .await
        .unwrap();
        assert_eq!(journal_count, 1);
        let snapshot_count: i64 = sqlx::query_scalar(
            "SELECT count(*)::bigint FROM money_transaction_snapshots WHERE company_id='co' AND source_type='finance_payment' AND source_id='refund-payment-rfpoolb37-confirm-001'",
        )
        .fetch_one(&mut *replay_tx)
        .await
        .unwrap();
        assert_eq!(snapshot_count, 1);
        let after_deliveries: Vec<(String, String, i64)> = sqlx::query_as(
            "SELECT id,user_id,record_version FROM staff_notifications WHERE record_type='refund' AND record_id='ref-rfpoolb37' AND message='Refund bank evidence matched: review the remaining obligation' ORDER BY user_id",
        )
        .fetch_all(&mut *replay_tx)
        .await
        .unwrap();
        assert_eq!(after_deliveries, deliveries);
        drop(replay_tx);
        let result_json: Option<String> = sqlx::query_scalar(
            "SELECT result_json::text FROM command_receipts WHERE command_id='rfpoolb37-export-001'",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        let recovered: serde_json::Value =
            serde_json::from_str(&result_json.unwrap()).unwrap();
        assert_eq!(
            recovered["content"].as_str(),
            Some(exported.content.as_str())
        );
        assert_eq!(
            recovered["sha256"].as_str(),
            Some(exported.sha256.as_str())
        );
    })
    .await;
}

#[tokio::test]
async fn billing_correction_post_notification_fault_rollback_retry_replay_postgres_legs() {
    fixture::with_database(4, |pool| async move {
        seed(&pool).await;
        let base = baseline_counts(&pool).await;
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
            &CommandKey::new("bcfault05-prep-001").unwrap(),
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
        sqlx::query(
            "INSERT INTO company_fx_rates(id,company_id,currency,effective_date,currency_per_usd,confirmed_by,confirmed_at,note) VALUES('fx-bcfault05','co','THB','2026-01-01',36,'maker-1',1,'')",
        )
        .execute(&mut *tx)
        .await
        .unwrap();
        let invoice_before: (String, i64, i64, i64) = sqlx::query_as(
            "SELECT status,outstanding_minor,base_outstanding_minor,version::bigint FROM finance_invoices WHERE id='inv-1'",
        )
        .fetch_one(&mut *tx)
        .await
        .unwrap();
        assert_eq!(
            invoice_before,
            ("partially_paid".to_owned(), 6000, 6000, 2)
        );
        sqlx::raw_sql(sqlx::AssertSqlSafe(format!(
            "CREATE FUNCTION billing_refund_notification_fault05() RETURNS trigger LANGUAGE plpgsql AS $$ BEGIN RAISE EXCEPTION 'BILLING_REFUND_NOTIFICATION_FAULT' USING ERRCODE='23514'; END; $$; CREATE TRIGGER billing_refund_notification_fault05 BEFORE INSERT ON staff_notifications FOR EACH ROW WHEN (NEW.record_id='{}' AND NEW.company_id='co') EXECUTE FUNCTION billing_refund_notification_fault05();",
            format!("refund-{}", prepared.id)
        )))
        .execute(&mut *tx)
        .await
        .unwrap();
        let post_key = CommandKey::new("bcfault05-post-001").unwrap();
        sqlx::raw_sql("SAVEPOINT billing_notification_fault_guard")
            .execute(&mut *tx)
            .await
            .unwrap();
        let fault_error = post_billing_correction(
            &mut tx,
            &approver(),
            &approve_facts(),
            &post_key,
            &prepared.id,
            &BillingCorrectionDecisionInput {
                expected_version: 1,
                reason: "Reviewed full credit, corrected price and retained actual refund".to_owned(),
            },
            20,
        )
        .await
        .err()
        .unwrap();
        match &fault_error {
            PgTransactionError::Persistence(error) => {
                assert_eq!(error.code, "POSTGRES_OPERATION_FAILED");
                assert_eq!(error.sql_state(), Some("23514"));
            }
            PgTransactionError::Business(error) => {
                panic!("unexpected business fault {}", error.code)
            }
        }
        sqlx::raw_sql("ROLLBACK TO SAVEPOINT billing_notification_fault_guard")
            .execute(&mut *tx)
            .await
            .unwrap();
        sqlx::raw_sql("RELEASE SAVEPOINT billing_notification_fault_guard")
            .execute(&mut *tx)
            .await
            .unwrap();
        sqlx::raw_sql(
            "DROP TRIGGER billing_refund_notification_fault05 ON staff_notifications; DROP FUNCTION billing_refund_notification_fault05();",
        )
        .execute(&mut *tx)
        .await
        .unwrap();
        assert_eq!(counts_in_tx(&mut tx).await, after_prepare);
        let correction_after_fault: (String, i64) = sqlx::query_as(
            "SELECT status,version::bigint FROM finance_billing_corrections WHERE id=$1",
        )
        .bind(&prepared.id)
        .fetch_one(&mut *tx)
        .await
        .unwrap();
        assert_eq!(correction_after_fault, ("draft".to_owned(), 1));
        let invoice_after_fault: (String, i64, i64, i64) = sqlx::query_as(
            "SELECT status,outstanding_minor,base_outstanding_minor,version::bigint FROM finance_invoices WHERE id='inv-1'",
        )
        .fetch_one(&mut *tx)
        .await
        .unwrap();
        assert_eq!(invoice_after_fault, invoice_before);
        let refund_count: i64 = sqlx::query_scalar(
            "SELECT count(*)::bigint FROM finance_refund_obligations WHERE id=$1",
        )
        .bind(format!("refund-{}", prepared.id))
        .fetch_one(&mut *tx)
        .await
        .unwrap();
        assert_eq!(refund_count, 0);
        let notification_count: i64 = sqlx::query_scalar(
            "SELECT count(*)::bigint FROM staff_notifications WHERE id LIKE 'bcfault05-post-001-%'",
        )
        .fetch_one(&mut *tx)
        .await
        .unwrap();
        assert_eq!(notification_count, 0);
        let receipt_count: i64 = sqlx::query_scalar(
            "SELECT count(*)::bigint FROM command_receipts WHERE command_id='bcfault05-post-001'",
        )
        .fetch_one(&mut *tx)
        .await
        .unwrap();
        assert_eq!(receipt_count, 0);
        let audit_count: i64 = sqlx::query_scalar(
            "SELECT count(*)::bigint FROM audit_events WHERE command_id='bcfault05-post-001'",
        )
        .fetch_one(&mut *tx)
        .await
        .unwrap();
        assert_eq!(audit_count, 0);
        let outbox_count: i64 = sqlx::query_scalar(
            "SELECT count(*)::bigint FROM outbox_events WHERE command_id='bcfault05-post-001'",
        )
        .fetch_one(&mut *tx)
        .await
        .unwrap();
        assert_eq!(outbox_count, 0);
        let evidence_count: i64 = sqlx::query_scalar(
            "SELECT count(*)::bigint FROM decision_evidence WHERE command_id='bcfault05-post-001'",
        )
        .fetch_one(&mut *tx)
        .await
        .unwrap();
        assert_eq!(evidence_count, 0);
        let journal_count: i64 = sqlx::query_scalar(
            "SELECT count(*)::bigint FROM finance_journals WHERE source_type='business_billing_credit' AND source_id=$1",
        )
        .bind(&prepared.id)
        .fetch_one(&mut *tx)
        .await
        .unwrap();
        assert_eq!(journal_count, 0);
        let run_count: i64 = sqlx::query_scalar(
            "SELECT count(*)::bigint FROM finance_business_billing_runs WHERE parent_run_id='bill-1'",
        )
        .fetch_one(&mut *tx)
        .await
        .unwrap();
        assert_eq!(run_count, 0);
        let posted = post_billing_correction(
            &mut tx,
            &approver(),
            &approve_facts(),
            &post_key,
            &prepared.id,
            &BillingCorrectionDecisionInput {
                expected_version: 1,
                reason: "Reviewed full credit, corrected price and retained actual refund".to_owned(),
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
        assert_eq!(
            posted.refund_id,
            Some(format!("refund-{}", prepared.id))
        );
        let posted_counts = counts_in_tx(&mut tx).await;
        let replayed = post_billing_correction(
            &mut tx,
            &approver(),
            &approve_facts(),
            &post_key,
            &prepared.id,
            &BillingCorrectionDecisionInput {
                expected_version: 1,
                reason: "Reviewed full credit, corrected price and retained actual refund".to_owned(),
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
        assert_eq!(counts_in_tx(&mut tx).await, posted_counts);
        let conflict_error = post_billing_correction(
            &mut tx,
            &approver(),
            &approve_facts(),
            &post_key,
            &prepared.id,
            &BillingCorrectionDecisionInput {
                expected_version: 1,
                reason: "Different reviewed reason for the same command".to_owned(),
            },
            20,
        )
        .await
        .err()
        .unwrap();
        assert_eq!(error_code(&conflict_error), "IDEMPOTENCY_CONFLICT");
        assert_eq!(counts_in_tx(&mut tx).await, posted_counts);
        let invoice_after_post: (String, i64) = sqlx::query_as(
            "SELECT status,outstanding_minor FROM finance_invoices WHERE id='inv-1'",
        )
        .fetch_one(&mut *tx)
        .await
        .unwrap();
        assert_eq!(invoice_after_post, ("paid".to_owned(), 0));
        let obligation: (String, i64, i64, String) = sqlx::query_as(
            "SELECT direction,amount_minor,outstanding_minor,billing_correction_id FROM finance_refund_obligations WHERE id=$1",
        )
        .bind(format!("refund-{}", prepared.id))
        .fetch_one(&mut *tx)
        .await
        .unwrap();
        assert_eq!(
            obligation,
            ("outgoing".to_owned(), 4000, 4000, prepared.id.clone())
        );
        let notifications: Vec<(String, String, String, String, String)> = sqlx::query_as(
            "SELECT id,user_id,record_type,record_id,message FROM staff_notifications WHERE record_id=$1 ORDER BY user_id",
        )
        .bind(format!("refund-{}", prepared.id))
        .fetch_all(&mut *tx)
        .await
        .unwrap();
        assert_eq!(
            notifications,
            vec![
                (
                    "bcfault05-post-001-approver-2".to_owned(),
                    "approver-2".to_owned(),
                    "refund".to_owned(),
                    format!("refund-{}", prepared.id),
                    "Reviewed billing credit requires independent refund beneficiary approval".to_owned(),
                ),
                (
                    "bcfault05-post-001-manager-1".to_owned(),
                    "manager-1".to_owned(),
                    "refund".to_owned(),
                    format!("refund-{}", prepared.id),
                    "Reviewed billing credit requires independent refund beneficiary approval".to_owned(),
                ),
                (
                    "bcfault05-post-001-owner-1".to_owned(),
                    "owner-1".to_owned(),
                    "refund".to_owned(),
                    format!("refund-{}", prepared.id),
                    "Reviewed billing credit requires independent refund beneficiary approval".to_owned(),
                ),
            ]
        );
        let receipt_count: i64 = sqlx::query_scalar(
            "SELECT count(*)::bigint FROM command_receipts WHERE command_id='bcfault05-post-001'",
        )
        .fetch_one(&mut *tx)
        .await
        .unwrap();
        assert_eq!(receipt_count, 1);
        let audit_count: i64 = sqlx::query_scalar(
            "SELECT count(*)::bigint FROM audit_events WHERE command_id='bcfault05-post-001'",
        )
        .fetch_one(&mut *tx)
        .await
        .unwrap();
        assert_eq!(audit_count, 1);
        let outbox_count: i64 = sqlx::query_scalar(
            "SELECT count(*)::bigint FROM outbox_events WHERE command_id='bcfault05-post-001'",
        )
        .fetch_one(&mut *tx)
        .await
        .unwrap();
        assert_eq!(outbox_count, 1);
        let obligation_count: i64 = sqlx::query_scalar(
            "SELECT count(*)::bigint FROM finance_refund_obligations WHERE id=$1",
        )
        .bind(format!("refund-{}", prepared.id))
        .fetch_one(&mut *tx)
        .await
        .unwrap();
        assert_eq!(obligation_count, 1);
        tx.rollback().await.unwrap();
        assert_eq!(baseline_counts(&pool).await, base);
    })
    .await;
}

async fn nine_table_snapshot(tx: &mut sqlx::Transaction<'_, sqlx::Postgres>) -> Vec<Vec<String>> {
    let mut tables = Vec::new();
    for table in [
        "finance_journals",
        "finance_journal_lines",
        "finance_invoices",
        "finance_business_billing_runs",
        "finance_billing_corrections",
        "money_transaction_snapshots",
        "command_receipts",
        "audit_events",
        "outbox_events",
    ] {
        let rows: Vec<String> = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
            "SELECT row_to_json(t)::text FROM {table} t ORDER BY row_to_json(t)::text"
        )))
        .fetch_all(&mut **tx)
        .await
        .unwrap();
        tables.push(rows);
    }
    tables
}

async fn assert_command_counts(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    key: &str,
    expected: i64,
) {
    for table in ["command_receipts", "audit_events", "outbox_events"] {
        let count: i64 = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
            "SELECT count(*)::bigint FROM {table} WHERE command_id=$1"
        )))
        .bind(key)
        .fetch_one(&mut **tx)
        .await
        .unwrap();
        assert_eq!(count, expected, "{table} {key}");
    }
}

#[tokio::test]
async fn billing_correction_replacement_post_outbox_fault_rollback_retry_replay_postgres_legs() {
    fixture::with_database(4, |pool| async move {
        seed(&pool).await;
        let base = baseline_counts(&pool).await;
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
            &CommandKey::new("bcpostc06-prep-001").unwrap(),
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
        sqlx::query(
            "INSERT INTO company_fx_rates(id,company_id,currency,effective_date,currency_per_usd,confirmed_by,confirmed_at,note) VALUES('fx-bcpostc06','co','THB','2026-01-01',36,'maker-1',1,'')",
        )
        .execute(&mut *tx)
        .await
        .unwrap();
        let before = nine_table_snapshot(&mut tx).await;
        let invoice_before: (String, i64, i64, i64, Option<String>) = sqlx::query_as(
            "SELECT status,outstanding_minor,base_outstanding_minor,version::bigint,journal_id FROM finance_invoices WHERE id='inv-1'",
        )
        .fetch_one(&mut *tx)
        .await
        .unwrap();
        assert_eq!(
            invoice_before,
            (
                "partially_paid".to_owned(),
                6000,
                6000,
                2,
                Some("jrn-inv-1".to_owned())
            )
        );
        sqlx::raw_sql(
            "CREATE FUNCTION billing_replacement_post_fault06() RETURNS trigger LANGUAGE plpgsql AS $$ BEGIN RAISE EXCEPTION 'FINANCE_POST_LATE_OUTBOX' USING ERRCODE='23514'; END; $$; CREATE TRIGGER billing_replacement_post_fault06 AFTER INSERT ON outbox_events FOR EACH ROW WHEN (NEW.event_type='finance.invoice.post') EXECUTE FUNCTION billing_replacement_post_fault06();",
        )
        .execute(&mut *tx)
        .await
        .unwrap();
        let post_key = CommandKey::new("bcpostc06-post-001").unwrap();
        let inner_key = "bcpostc06-post-001:replacement-post";
        sqlx::raw_sql("SAVEPOINT billing_replacement_post_fault_guard")
            .execute(&mut *tx)
            .await
            .unwrap();
        let fault_error = post_billing_correction(
            &mut tx,
            &approver(),
            &approve_facts(),
            &post_key,
            &prepared.id,
            &BillingCorrectionDecisionInput {
                expected_version: 1,
                reason: "Independent retained full credit and replacement review".to_owned(),
            },
            20,
        )
        .await
        .err()
        .unwrap();
        match &fault_error {
            PgTransactionError::Persistence(error) => {
                assert_eq!(error.code, "POSTGRES_OPERATION_FAILED");
                assert_eq!(error.sql_state(), Some("23514"));
            }
            PgTransactionError::Business(error) => {
                assert_eq!(error.code, "FINANCE_OWNER_WRITE_UNAVAILABLE");
            }
        }
        sqlx::raw_sql("ROLLBACK TO SAVEPOINT billing_replacement_post_fault_guard")
            .execute(&mut *tx)
            .await
            .unwrap();
        sqlx::raw_sql("RELEASE SAVEPOINT billing_replacement_post_fault_guard")
            .execute(&mut *tx)
            .await
            .unwrap();
        sqlx::raw_sql(
            "DROP TRIGGER billing_replacement_post_fault06 ON outbox_events; DROP FUNCTION billing_replacement_post_fault06();",
        )
        .execute(&mut *tx)
        .await
        .unwrap();
        assert_eq!(nine_table_snapshot(&mut tx).await, before);
        let correction_after_fault: (String, i64) = sqlx::query_as(
            "SELECT status,version::bigint FROM finance_billing_corrections WHERE id=$1",
        )
        .bind(&prepared.id)
        .fetch_one(&mut *tx)
        .await
        .unwrap();
        assert_eq!(correction_after_fault, ("draft".to_owned(), 1));
        let invoice_after_fault: (String, i64, i64, i64, Option<String>) = sqlx::query_as(
            "SELECT status,outstanding_minor,base_outstanding_minor,version::bigint,journal_id FROM finance_invoices WHERE id='inv-1'",
        )
        .fetch_one(&mut *tx)
        .await
        .unwrap();
        assert_eq!(invoice_after_fault, invoice_before);
        let run_count: i64 = sqlx::query_scalar(
            "SELECT count(*)::bigint FROM finance_business_billing_runs WHERE parent_run_id='bill-1'",
        )
        .fetch_one(&mut *tx)
        .await
        .unwrap();
        assert_eq!(run_count, 0);
        let journal_count: i64 = sqlx::query_scalar(
            "SELECT count(*)::bigint FROM finance_journals WHERE source_type='business_billing_credit' AND source_id=$1",
        )
        .bind(&prepared.id)
        .fetch_one(&mut *tx)
        .await
        .unwrap();
        assert_eq!(journal_count, 0);
        let refund_count: i64 = sqlx::query_scalar(
            "SELECT count(*)::bigint FROM finance_refund_obligations WHERE billing_correction_id=$1",
        )
        .bind(&prepared.id)
        .fetch_one(&mut *tx)
        .await
        .unwrap();
        assert_eq!(refund_count, 0);
        let notification_count: i64 = sqlx::query_scalar(
            "SELECT count(*)::bigint FROM staff_notifications WHERE record_id=$1",
        )
        .bind(format!("refund-{}", prepared.id))
        .fetch_one(&mut *tx)
        .await
        .unwrap();
        assert_eq!(notification_count, 0);
        for key in ["bcpostc06-post-001", inner_key] {
            assert_command_counts(&mut tx, key, 0).await;
        }
        assert_eq!(counts_in_tx(&mut tx).await, after_prepare);
        let posted = post_billing_correction(
            &mut tx,
            &approver(),
            &approve_facts(),
            &post_key,
            &prepared.id,
            &BillingCorrectionDecisionInput {
                expected_version: 1,
                reason: "Independent retained full credit and replacement review".to_owned(),
            },
            20,
        )
        .await
        .unwrap();
        assert_eq!(posted.id, prepared.id);
        assert_eq!(posted.status, "posted");
        assert_eq!(posted.version, 2);
        assert_eq!(
            posted.credit_journal_id,
            "journal-bcpostc06-post-001:credit"
        );
        assert_eq!(
            posted.replacement_bill_id,
            "business-bill-bcpostc06-post-001:replacement"
        );
        assert_eq!(posted.credited_minor, 6000);
        assert_eq!(posted.refund_minor, 4000);
        assert_eq!(
            posted.refund_id,
            Some(format!("refund-{}", prepared.id))
        );
        let posted_counts = counts_in_tx(&mut tx).await;
        let replayed = post_billing_correction(
            &mut tx,
            &approver(),
            &approve_facts(),
            &post_key,
            &prepared.id,
            &BillingCorrectionDecisionInput {
                expected_version: 1,
                reason: "Independent retained full credit and replacement review".to_owned(),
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
        assert_eq!(counts_in_tx(&mut tx).await, posted_counts);
        let snapshot_after_replay = nine_table_snapshot(&mut tx).await;
        let conflict_error = post_billing_correction(
            &mut tx,
            &approver(),
            &approve_facts(),
            &post_key,
            &prepared.id,
            &BillingCorrectionDecisionInput {
                expected_version: 1,
                reason: "Different reviewed reason for the same command".to_owned(),
            },
            20,
        )
        .await
        .err()
        .unwrap();
        assert_eq!(error_code(&conflict_error), "IDEMPOTENCY_CONFLICT");
        assert_eq!(counts_in_tx(&mut tx).await, posted_counts);
        assert_eq!(nine_table_snapshot(&mut tx).await, snapshot_after_replay);
        let correction_after_post: (String, i64) = sqlx::query_as(
            "SELECT status,version::bigint FROM finance_billing_corrections WHERE id=$1",
        )
        .bind(&prepared.id)
        .fetch_one(&mut *tx)
        .await
        .unwrap();
        assert_eq!(correction_after_post, ("posted".to_owned(), 2));
        let replacement: (i64, String, i64, Option<String>) = sqlx::query_as(
            "SELECT i.total_minor,i.status,i.version::bigint,i.journal_id FROM finance_business_billing_runs b JOIN finance_invoices i ON i.id=b.invoice_id WHERE b.id=$1",
        )
        .bind(&posted.replacement_bill_id)
        .fetch_one(&mut *tx)
        .await
        .unwrap();
        assert_eq!(
            replacement,
            (
                10000,
                "posted".to_owned(),
                2,
                Some("journal-bcpostc06-post-001:replacement-post".to_owned())
            )
        );
        let replacement_invoice_id: String = sqlx::query_scalar(
            "SELECT invoice_id FROM finance_business_billing_runs WHERE id=$1",
        )
        .bind(&posted.replacement_bill_id)
        .fetch_one(&mut *tx)
        .await
        .unwrap();
        let credit_journal_count: i64 = sqlx::query_scalar(
            "SELECT count(*)::bigint FROM finance_journals WHERE id='journal-bcpostc06-post-001:credit'",
        )
        .fetch_one(&mut *tx)
        .await
        .unwrap();
        assert_eq!(credit_journal_count, 1);
        let replacement_journal_count: i64 = sqlx::query_scalar(
            "SELECT count(*)::bigint FROM finance_journals WHERE id='journal-bcpostc06-post-001:replacement-post'",
        )
        .fetch_one(&mut *tx)
        .await
        .unwrap();
        assert_eq!(replacement_journal_count, 1);
        let money_count: i64 = sqlx::query_scalar(
            "SELECT count(*)::bigint FROM money_transaction_snapshots WHERE source_type='finance_invoice' AND source_id=$1 AND amount_kind='total'",
        )
        .bind(&replacement_invoice_id)
        .fetch_one(&mut *tx)
        .await
        .unwrap();
        assert_eq!(money_count, 1);
        for key in ["bcpostc06-post-001", inner_key] {
            assert_command_counts(&mut tx, key, 1).await;
        }
        tx.rollback().await.unwrap();
        assert_eq!(baseline_counts(&pool).await, base);
    })
    .await;
}
