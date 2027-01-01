#![allow(dead_code)]
#[path = "../../support/finance/review-composition.rs"]
mod review;
use erpx_commercial_server::public::purchases::{
    PackageEnforcementMode, current_package_catalogue,
};
use erpx_finance_server::public::finance_billing_correction_command::{
    BillingCorrectionDecisionInput, BillingCorrectionInput, BillingRevisionBillingInput,
    BillingRevisionInput,
};
use erpx_finance_server::public::finance_billing_correction_command_http::{
    FinanceBillingCorrectionCommandHttpBackend, FinanceBillingCorrectionDecideRequest,
    FinanceBillingCorrectionDecideResult, FinanceBillingCorrectionPrepareRequest,
    FinanceBillingRevisionPrepareRequest,
};
use erpx_platform_composition::finance_billing_correction_command::FinanceBillingCorrectionCommandBackend;
use erpx_platform_composition::finance_journal_detail_http::FinanceJournalReadScopeHeaders;
use erpx_platform_runtime_server::public::http_support::{HeaderMap, HeaderValue};
use erpx_platform_shared_server::public::{CommandKey, FailureKind, HoldingId};
use std::sync::Arc;

const CONTENT: &str = r#"{"chartId":"chart","partyId":"cust-1","number":"C-1","name":"Contract","currency":"THB","startDate":"2026-01-01","endDate":"2026-12-31","reason":"Seed reason","cycle":"once","pricing":{"kind":"flat","amount":"100.00"},"receivableAccountId":"acc-rec","deferredAccountId":"acc-def","taxBps":0,"dimensions":{},"obligations":[{"key":"svc","name":"Service","standalonePrice":"100.00","revenueAccountId":"acc-rev","mode":"point","milestones":[]}]}"#;

fn backend(p: &review::Prepared) -> FinanceBillingCorrectionCommandBackend {
    FinanceBillingCorrectionCommandBackend {
        policy: Arc::new(review::account::fixture::account::policy()),
        scopes: Arc::new(FinanceJournalReadScopeHeaders),
        authorizer: p.authorizer.clone(),
        holding: HoldingId::new("h001").unwrap(),
        catalogue: Arc::new(current_package_catalogue().unwrap()),
        clock: p.system.scenario.clock.clone(),
        purchase_mode: PackageEnforcementMode::Enforced,
    }
}

fn headers(token: &str, assignment: &str, revision: Option<&str>) -> HeaderMap {
    let mut headers = HeaderMap::new();
    let mut put = |name: &'static str, value: String| {
        headers.insert(name, HeaderValue::from_str(&value).unwrap());
    };
    put("host", "acme.example.test".to_owned());
    put("cookie", format!("__Host-erpx-product={token}"));
    put("x-erpx-context-company", "company".to_owned());
    put("x-erpx-context-assignment", assignment.to_owned());
    if let Some(revision) = revision {
        put("x-erpx-context-revision", revision.to_owned());
    }
    put("x-erpx-context-assignment-version", "3".to_owned());
    headers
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
        period_id: "billing-period".to_owned(),
        entry_date: "2026-06-15".to_owned(),
    }
}

fn revision_input() -> BillingRevisionInput {
    BillingRevisionInput {
        expected_version: 1,
        invoice_expected_version: Some(2),
        billing: BillingRevisionBillingInput {
            month: None,
            invoice_date: "2026-06-15".to_owned(),
            due_date: "2026-07-15".to_owned(),
            usage_units: 0,
            usage_evidence: String::new(),
        },
        pricing: None,
        obligations: None,
        reason: "Reviewed revision".to_owned(),
    }
}

async fn seed(p: &review::Prepared) {
    sqlx::raw_sql(
        "INSERT INTO finance_company_tools(company_id,tool,enabled,changed_by,reason,updated_at) VALUES \
         ('company','business_contracts',1,'fixture-a','seed',0); \
         INSERT INTO finance_parties(id,company_id,kind,code,name,currency,created_at,updated_at) VALUES \
         ('cust-1','company','customer','C1','Customer','THB',0,0); \
         INSERT INTO finance_accounts(id,chart_id,company_id,code,name,category,currency,control_kind,status,created_at,updated_at) VALUES \
         ('acc-rec','chart','company','110','Receivable','asset','THB','receivable','active',0,0), \
         ('acc-def','chart','company','210','Deferred','liability','THB','none','active',0,0), \
         ('acc-rev','chart','company','401','Revenue','revenue','THB','none','active',0,0); \
         INSERT INTO finance_periods(id,company_id,name,start_date,end_date,created_at) VALUES \
         ('billing-period','company','Billing','2026-01-01','2026-12-31',0);",
    )
    .execute(p.system.holdings[0].raw())
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO finance_business_contracts(id,company_id,root_id,number,name,chart_id,party_id,start_date,end_date,edition,version,status,content_json,source_hash,prepared_by,reason,created_at,updated_at) VALUES \
         ('contract-1','company','contract-1','C-1','Contract','chart','cust-1','2026-01-01','2026-12-31',1,3,'active',$1,'contract-hash','fixture-a','Seed reason',0,0)",
    )
    .bind(CONTENT)
    .execute(p.system.holdings[0].raw())
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO finance_business_contracts(id,company_id,root_id,number,name,chart_id,party_id,start_date,end_date,edition,version,status,content_json,source_hash,prepared_by,reason,created_at,updated_at) VALUES \
         ('contract-2','company','root-2','C-2','Contract','chart','cust-1','2026-01-01','2026-12-31',1,3,'active',$1,'contract-hash','fixture-a','Seed reason',0,0)",
    )
    .bind(CONTENT)
    .execute(p.system.holdings[0].raw())
    .await
    .unwrap();
    sqlx::raw_sql(
        "INSERT INTO finance_journals(id,company_id,chart_id,period_id,journal_number,entry_date,currency,fx_rate_micros,source_type,source_id,status,created_by,posted_by,posted_at,created_at,updated_at) VALUES \
         ('jrn-inv-1','company','chart','billing-period','J-1','2026-01-15','THB',1000000,'invoice','inv-1','posted','fixture-a','fixture-a',1,1,1); \
         INSERT INTO finance_journal_lines(id,journal_id,account_id,debit_minor,credit_minor,base_debit_minor,base_credit_minor,ordinal) VALUES \
         ('ln-1','jrn-inv-1','acc-rec',10000,0,10000,0,0), \
         ('ln-2','jrn-inv-1','acc-def',0,10000,0,10000,1); \
         INSERT INTO finance_invoices(id,company_id,party_id,kind,invoice_number,invoice_date,due_date,currency,subtotal_minor,tax_minor,total_minor,outstanding_minor,base_total_minor,base_outstanding_minor,fx_rate_micros,debit_account_id,credit_account_id,status,journal_id,version,created_by,created_at,updated_at) VALUES \
         ('inv-1','company','cust-1','receivable','INV-1','2026-01-15','2026-01-31','THB',10000,0,10000,6000,10000,6000,1000000,'acc-rec','acc-def','partially_paid','jrn-inv-1',2,'fixture-a',1,1), \
         ('inv-2','company','cust-1','receivable','INV-2','2026-01-15','2026-01-31','THB',10000,0,10000,10000,10000,10000,1000000,'acc-rec','acc-def','draft',NULL,2,'fixture-a',1,1); \
         INSERT INTO finance_business_billing_runs(id,company_id,contract_id,root_id,contract_version,billing_key,service_from,service_to,input_json,result_json,source_hash,invoice_id,invoice_version,created_by,created_at,no_charge_status,parent_run_id,parent_version,bill_edition,contract_content_json,revision_reason) VALUES \
         ('bill-1','company','contract-1','contract-1',3,'once','2026-01-01','2026-12-31','{\"invoiceDate\":\"2026-01-15\",\"dueDate\":\"2026-01-31\",\"usageUnits\":0,\"usageEvidence\":\"\"}','{\"subtotal\":\"100.00\",\"tax\":\"0.00\"}','bill-hash-1','inv-1',2,'fixture-a',1,NULL,NULL,NULL,1,NULL,NULL), \
         ('bill-2','company','contract-2','root-2',3,'once','2026-01-01','2026-12-31','{\"invoiceDate\":\"2026-01-15\",\"dueDate\":\"2026-01-31\",\"usageUnits\":0,\"usageEvidence\":\"\"}','{\"subtotal\":\"100.00\",\"tax\":\"0.00\"}','bill-hash-2','inv-2',2,'fixture-a',1,NULL,NULL,NULL,1,NULL,NULL);",
    )
    .execute(p.system.holdings[0].raw())
    .await
    .unwrap();
}

async fn effects(p: &review::Prepared) -> (i64, i64, i64) {
    sqlx::query_as(
        "SELECT (SELECT count(*) FROM finance_billing_corrections),\
         (SELECT count(*) FROM finance_billing_corrections WHERE status='rejected'),\
         (SELECT count(*) FROM command_receipts)",
    )
    .fetch_one(p.system.holdings[0].raw())
    .await
    .unwrap()
}

async fn actor(p: &review::Prepared, command: &str) -> String {
    sqlx::query_scalar("SELECT actor_id FROM command_receipts WHERE command_id=$1")
        .bind(command)
        .fetch_one(p.system.holdings[0].raw())
        .await
        .unwrap()
}

#[tokio::test]
async fn billing_entrypoints_forward_active_selection_without_spoofed_user() {
    review::account::with_system(|system| async move {
        let p = review::setup_with_finance(system, true).await;
        seed(&p).await;
        let b = backend(&p);
        let key = CommandKey::new("billing-forward-prep-001").unwrap();
        let prepared = b
            .prepare_correction(FinanceBillingCorrectionPrepareRequest {
                host: "acme.example.test",
                holding_slug: "acme",
                headers: &headers(p.maker_token.expose(), "finance-fixture-a", Some("7")),
                key: &key,
                bill_id: "bill-1",
                input: correction_input(),
            })
            .await
            .unwrap();
        assert_eq!(prepared.status, "draft");
        assert_eq!(prepared.version, 1);
        assert_eq!(actor(&p, "billing-forward-prep-001").await, "fixture-a");
        let key = CommandKey::new("billing-forward-rej-001").unwrap();
        let decided = b
            .decide_correction(FinanceBillingCorrectionDecideRequest {
                host: "acme.example.test",
                holding_slug: "acme",
                headers: &headers(p.reviewer_token.expose(), "finance-fixture-b", Some("7")),
                key: &key,
                correction_id: &prepared.id,
                action: "reject",
                input: BillingCorrectionDecisionInput {
                    expected_version: 1,
                    reason: "Reviewed and rejected".to_owned(),
                },
            })
            .await
            .unwrap();
        match decided {
            FinanceBillingCorrectionDecideResult::Rejected(rejected) => {
                assert_eq!(rejected.id, prepared.id);
                assert_eq!(rejected.status, "rejected");
                assert_eq!(rejected.version, 2);
            }
            FinanceBillingCorrectionDecideResult::Posted(_) => {
                panic!("reject action must return the rejected outcome")
            }
        }
        assert_eq!(actor(&p, "billing-forward-rej-001").await, "fixture-b");
        let key = CommandKey::new("billing-forward-rev-001").unwrap();
        let revised = b
            .prepare_revision(FinanceBillingRevisionPrepareRequest {
                host: "acme.example.test",
                holding_slug: "acme",
                headers: &headers(p.maker_token.expose(), "finance-fixture-a", Some("7")),
                key: &key,
                bill_id: "bill-2",
                input: revision_input(),
            })
            .await
            .unwrap();
        assert!(!revised.id.is_empty());
        assert_eq!(actor(&p, "billing-forward-rev-001").await, "fixture-a");
    })
    .await;
}

#[tokio::test]
async fn billing_entrypoints_deny_stale_well_shaped_selection() {
    review::account::with_system(|system| async move {
        let p = review::setup_with_finance(system, true).await;
        seed(&p).await;
        let b = backend(&p);
        let before = effects(&p).await;
        let key = CommandKey::new("billing-stale-prep-001").unwrap();
        let error = b
            .prepare_correction(FinanceBillingCorrectionPrepareRequest {
                host: "acme.example.test",
                holding_slug: "acme",
                headers: &headers(p.maker_token.expose(), "finance-fixture-a", Some("6")),
                key: &key,
                bill_id: "bill-1",
                input: correction_input(),
            })
            .await
            .unwrap_err();
        assert_eq!(error.kind, FailureKind::Conflict);
        assert_eq!(error.code, "WORK_CONTEXT_CHANGED");
        let key = CommandKey::new("billing-stale-decide-001").unwrap();
        let error = b
            .decide_correction(FinanceBillingCorrectionDecideRequest {
                host: "acme.example.test",
                holding_slug: "acme",
                headers: &headers(p.reviewer_token.expose(), "finance-fixture-b", Some("6")),
                key: &key,
                correction_id: "billing-stale-correction",
                action: "reject",
                input: BillingCorrectionDecisionInput {
                    expected_version: 1,
                    reason: "Reviewed and rejected".to_owned(),
                },
            })
            .await
            .unwrap_err();
        assert_eq!(error.kind, FailureKind::Conflict);
        assert_eq!(error.code, "WORK_CONTEXT_CHANGED");
        let key = CommandKey::new("billing-stale-rev-001").unwrap();
        let error = b
            .prepare_revision(FinanceBillingRevisionPrepareRequest {
                host: "acme.example.test",
                holding_slug: "acme",
                headers: &headers(p.maker_token.expose(), "finance-fixture-a", Some("6")),
                key: &key,
                bill_id: "bill-2",
                input: revision_input(),
            })
            .await
            .unwrap_err();
        assert_eq!(error.kind, FailureKind::Conflict);
        assert_eq!(error.code, "WORK_CONTEXT_CHANGED");
        assert_eq!(effects(&p).await, before);
    })
    .await;
}

#[tokio::test]
async fn billing_entrypoints_fail_closed_on_missing_context_header() {
    review::account::with_system(|system| async move {
        let p = review::setup_with_finance(system, true).await;
        seed(&p).await;
        let b = backend(&p);
        let before = effects(&p).await;
        let key = CommandKey::new("billing-missing-prep-001").unwrap();
        let error = b
            .prepare_correction(FinanceBillingCorrectionPrepareRequest {
                host: "acme.example.test",
                holding_slug: "acme",
                headers: &headers(p.maker_token.expose(), "finance-fixture-a", None),
                key: &key,
                bill_id: "bill-1",
                input: correction_input(),
            })
            .await
            .unwrap_err();
        assert_eq!(error.kind, FailureKind::Conflict);
        assert_eq!(error.code, "WORK_CONTEXT_CHANGED");
        let key = CommandKey::new("billing-missing-decide-001").unwrap();
        let error = b
            .decide_correction(FinanceBillingCorrectionDecideRequest {
                host: "acme.example.test",
                holding_slug: "acme",
                headers: &headers(p.reviewer_token.expose(), "finance-fixture-b", None),
                key: &key,
                correction_id: "billing-missing-correction",
                action: "reject",
                input: BillingCorrectionDecisionInput {
                    expected_version: 1,
                    reason: "Reviewed and rejected".to_owned(),
                },
            })
            .await
            .unwrap_err();
        assert_eq!(error.kind, FailureKind::Conflict);
        assert_eq!(error.code, "WORK_CONTEXT_CHANGED");
        let key = CommandKey::new("billing-missing-rev-001").unwrap();
        let error = b
            .prepare_revision(FinanceBillingRevisionPrepareRequest {
                host: "acme.example.test",
                holding_slug: "acme",
                headers: &headers(p.maker_token.expose(), "finance-fixture-a", None),
                key: &key,
                bill_id: "bill-2",
                input: revision_input(),
            })
            .await
            .unwrap_err();
        assert_eq!(error.kind, FailureKind::Conflict);
        assert_eq!(error.code, "WORK_CONTEXT_CHANGED");
        assert_eq!(effects(&p).await, before);
    })
    .await;
}

async fn billing_post_counts(p: &review::Prepared) -> Vec<i64> {
    sqlx::query_scalar(
        "SELECT ARRAY[\
         (SELECT count(*) FROM money_transaction_snapshots),\
         (SELECT count(*) FROM finance_journals),\
         (SELECT count(*) FROM finance_journal_lines),\
         (SELECT count(*) FROM finance_invoices),\
         (SELECT count(*) FROM finance_business_billing_runs),\
         (SELECT count(*) FROM finance_refund_obligations),\
         (SELECT count(*) FROM staff_notifications),\
         (SELECT count(*) FROM inbox_events),\
         (SELECT count(*) FROM inbox_deliveries),\
         (SELECT count(*) FROM decision_evidence),\
         (SELECT count(*) FROM command_receipts),\
         (SELECT count(*) FROM audit_events WHERE command_id LIKE 'billing-atomic-post-001%'),\
         (SELECT count(*) FROM outbox_events WHERE command_id LIKE 'billing-atomic-post-001%')]",
    )
    .fetch_one(p.system.holdings[0].raw())
    .await
    .unwrap()
}

#[tokio::test]
async fn billing_entrypoints_rollback_late_replacement_failure_and_retry_post() {
    review::account::with_system(|system| async move {
        let p = review::setup_with_finance(system, true).await;
        seed(&p).await;
        let pool = p.system.holdings[0].raw();
        sqlx::query(
            "INSERT INTO money_transaction_snapshots(company_id,source_type,source_id,amount_kind,transaction_date,currency,currency_scale,amount_units,usd_units,fx_rate_id,used_latest_fallback,captured_at) \
             VALUES('company','finance_invoice','inv-1','total','2026-01-15'::date,'THB',2,10000,5000,'rate',false,1)",
        )
        .execute(pool)
        .await
        .unwrap();
        let b = backend(&p);
        let prepared = b
            .prepare_correction(FinanceBillingCorrectionPrepareRequest {
                host: "acme.example.test",
                holding_slug: "acme",
                headers: &headers(p.maker_token.expose(), "finance-fixture-a", Some("7")),
                key: &CommandKey::new("billing-atomic-prep-001").unwrap(),
                bill_id: "bill-1",
                input: correction_input(),
            })
            .await
            .unwrap();
        let reviewer = headers(p.reviewer_token.expose(), "finance-fixture-b", Some("7"));
        let key = CommandKey::new("billing-atomic-post-001").unwrap();
        let request = || FinanceBillingCorrectionDecideRequest {
            host: "acme.example.test",
            holding_slug: "acme",
            headers: &reviewer,
            key: &key,
            correction_id: &prepared.id,
            action: "post",
            input: BillingCorrectionDecisionInput {
                expected_version: 1,
                reason: "Reviewed and approved".to_owned(),
            },
        };
        let before = billing_post_counts(&p).await;
        let refund_id = format!("refund-{}", prepared.id);
        sqlx::raw_sql(
            "INSERT INTO assignments(id,user_id,role,modules_json,company_id,branch_id,valid_from,valid_until,revoked_at,version,scope_kind,scope_node_id) \
             VALUES('finance-fixture-c','fixture-c','finance_approver','[]','company',NULL,0,9999999999999,NULL,1,'holding',NULL)",
        )
        .execute(pool)
        .await
        .unwrap();
        let refund_literal = refund_id.replace('\'', "''");
        sqlx::raw_sql(sqlx::AssertSqlSafe(format!(
            "CREATE SEQUENCE billing_post_fault_seen; \
             CREATE FUNCTION billing_post_fault() RETURNS trigger LANGUAGE plpgsql AS $$ \
             BEGIN \
             IF EXISTS (SELECT 1 FROM staff_notifications WHERE id='billing-atomic-post-001-fixture-c' \
             AND company_id='company' AND user_id='fixture-c' AND record_type='refund' AND record_id='{refund_literal}') THEN \
             PERFORM nextval('billing_post_fault_seen'); \
             RAISE EXCEPTION 'BILLING_REPLACEMENT_POST_FAULT' USING ERRCODE='23514'; \
             END IF; \
             RETURN NULL; END; $$; \
             CREATE CONSTRAINT TRIGGER billing_post_fault AFTER INSERT ON outbox_events \
             DEFERRABLE INITIALLY DEFERRED FOR EACH ROW \
             WHEN (NEW.command_id='billing-atomic-post-001:replacement-post') \
             EXECUTE FUNCTION billing_post_fault()"
        )))
        .execute(pool)
        .await
        .unwrap();
        let error = b.decide_correction(request()).await.unwrap_err();
        let reached: bool = sqlx::query_scalar("SELECT is_called FROM billing_post_fault_seen")
            .fetch_one(pool)
            .await
            .unwrap();
        assert!(reached, "failed before replacement post ({})", error.code);
        sqlx::raw_sql(
            "DROP TRIGGER billing_post_fault ON outbox_events; \
             DROP FUNCTION billing_post_fault(); DROP SEQUENCE billing_post_fault_seen",
        )
        .execute(pool)
        .await
        .unwrap();
        assert_eq!(billing_post_counts(&p).await, before);
        let unchanged: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM finance_billing_corrections c,finance_invoices i \
             WHERE c.id=$1 AND c.status='draft' AND c.version=1 AND i.id='inv-1' \
             AND i.status='partially_paid' AND i.version=2 \
             AND i.outstanding_minor=6000 AND i.base_outstanding_minor=6000)",
        )
        .bind(&prepared.id)
        .fetch_one(pool)
        .await
        .unwrap();
        assert!(unchanged);
        let notifications: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM staff_notifications WHERE company_id='company' \
             AND record_type='refund' AND record_id=$1",
        )
        .bind(&refund_id)
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(notifications, 0);
        let obligations: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM finance_refund_obligations WHERE company_id='company' \
             AND billing_correction_id=$1",
        )
        .bind(&prepared.id)
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(obligations, 0);
        let receipts: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM command_receipts WHERE command_id LIKE 'billing-atomic-post-001%'",
        )
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(receipts, 0);
        let outbox: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM outbox_events WHERE command_id LIKE 'billing-atomic-post-001%'",
        )
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(outbox, 0);
        let mut committed = None;
        for _ in 0..2 {
            let FinanceBillingCorrectionDecideResult::Posted(posted) =
                b.decide_correction(request()).await.unwrap()
            else {
                panic!("expected posted correction");
            };
            assert_eq!(posted.id, prepared.id);
            assert_eq!((posted.credited_minor, posted.refund_minor), (6000, 4000));
            assert_eq!(actor(&p, key.as_str()).await, "fixture-b");
            let reversals: i64 = sqlx::query_scalar(
                "SELECT count(*) FROM money_transaction_snapshots WHERE company_id='company' \
                 AND source_type='finance_billing_correction' AND source_id=$1 \
                 AND amount_kind='credit_total' AND amount_units=-10000 AND usd_units=-5000 AND fx_rate_id='rate' \
                 AND original_source_type='finance_invoice' AND original_source_id='inv-1' \
                 AND original_amount_kind='total'",
            )
            .bind(&prepared.id)
            .fetch_one(pool)
            .await
            .unwrap();
            assert_eq!(reversals, 1);
            let recipients: Vec<String> = sqlx::query_scalar(
                "SELECT user_id FROM staff_notifications WHERE company_id='company' \
                 AND record_type='refund' AND record_id=$1 ORDER BY user_id",
            )
            .bind(&refund_id)
            .fetch_all(pool)
            .await
            .unwrap();
            assert_eq!(recipients.len(), 1);
            assert_eq!(recipients[0], "fixture-c");
            let observed = (
                posted.credit_journal_id,
                posted.replacement_bill_id,
                posted.refund_id,
                billing_post_counts(&p).await,
            );
            if let Some(previous) = &committed {
                assert_eq!(previous, &observed);
            } else {
                committed = Some(observed);
            }
        }
    })
    .await;
}

async fn billing_row_snapshots(p: &review::Prepared) -> Vec<Vec<String>> {
    let mut snapshots = Vec::new();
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
        .fetch_all(p.system.holdings[0].raw())
        .await
        .unwrap();
        snapshots.push(rows);
    }
    snapshots
}

#[tokio::test]
async fn billing_entrypoints_rollback_norefund_replacement_failure_and_retry_post() {
    review::account::with_system(|system| async move {
        let p = review::setup_with_finance(system, true).await;
        seed(&p).await;
        let pool = p.system.holdings[0].raw();
        sqlx::query(
            "INSERT INTO finance_business_contracts(id,company_id,root_id,number,name,chart_id,party_id,start_date,end_date,edition,version,status,content_json,source_hash,prepared_by,reason,created_at,updated_at) VALUES \
             ('contract-3','company','root-3','C-3','Contract','chart','cust-1','2026-01-01','2026-12-31',1,3,'active',$1,'contract-hash','fixture-a','Seed reason',0,0)",
        )
        .bind(CONTENT)
        .execute(pool)
        .await
        .unwrap();
        sqlx::raw_sql(
            "INSERT INTO finance_journals(id,company_id,chart_id,period_id,journal_number,entry_date,currency,fx_rate_micros,source_type,source_id,status,created_by,posted_by,posted_at,created_at,updated_at) VALUES \
             ('jrn-inv-3','company','chart','billing-period','J-3','2026-01-15','THB',1000000,'invoice','inv-3','posted','fixture-a','fixture-a',1,1,1); \
             INSERT INTO finance_journal_lines(id,journal_id,account_id,debit_minor,credit_minor,base_debit_minor,base_credit_minor,ordinal) VALUES \
             ('ln-3','jrn-inv-3','acc-rec',10000,0,10000,0,0), \
             ('ln-4','jrn-inv-3','acc-def',0,10000,0,10000,1); \
             INSERT INTO finance_invoices(id,company_id,party_id,kind,invoice_number,invoice_date,due_date,currency,subtotal_minor,tax_minor,total_minor,outstanding_minor,base_total_minor,base_outstanding_minor,fx_rate_micros,debit_account_id,credit_account_id,status,journal_id,version,created_by,created_at,updated_at) VALUES \
             ('inv-3','company','cust-1','receivable','INV-3','2026-01-15','2026-01-31','THB',10000,0,10000,10000,10000,10000,1000000,'acc-rec','acc-def','posted','jrn-inv-3',2,'fixture-a',1,1); \
             INSERT INTO finance_business_billing_runs(id,company_id,contract_id,root_id,contract_version,billing_key,service_from,service_to,input_json,result_json,source_hash,invoice_id,invoice_version,created_by,created_at,no_charge_status,parent_run_id,parent_version,bill_edition,contract_content_json,revision_reason) VALUES \
             ('bill-3','company','contract-3','root-3',3,'once','2026-01-01','2026-12-31','{\"invoiceDate\":\"2026-01-15\",\"dueDate\":\"2026-01-31\",\"usageUnits\":0,\"usageEvidence\":\"\"}','{\"subtotal\":\"100.00\",\"tax\":\"0.00\"}','bill-hash-3','inv-3',2,'fixture-a',1,NULL,NULL,NULL,1,NULL,NULL)",
        )
        .execute(pool)
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO money_transaction_snapshots(company_id,source_type,source_id,amount_kind,transaction_date,currency,currency_scale,amount_units,usd_units,fx_rate_id,used_latest_fallback,captured_at) \
             VALUES('company','finance_invoice','inv-3','total','2026-01-15'::date,'THB',2,10000,5000,'rate',false,1)",
        )
        .execute(pool)
        .await
        .unwrap();
        let b = backend(&p);
        let prepared = b
            .prepare_correction(FinanceBillingCorrectionPrepareRequest {
                host: "acme.example.test",
                holding_slug: "acme",
                headers: &headers(p.maker_token.expose(), "finance-fixture-a", Some("7")),
                key: &CommandKey::new("billing-atomic-nr-prep-001").unwrap(),
                bill_id: "bill-3",
                input: correction_input(),
            })
            .await
            .unwrap();
        let reviewer = headers(p.reviewer_token.expose(), "finance-fixture-b", Some("7"));
        let key = CommandKey::new("billing-atomic-nr-post-001").unwrap();
        let request = || FinanceBillingCorrectionDecideRequest {
            host: "acme.example.test",
            holding_slug: "acme",
            headers: &reviewer,
            key: &key,
            correction_id: &prepared.id,
            action: "post",
            input: BillingCorrectionDecisionInput {
                expected_version: 1,
                reason: "Reviewed and approved".to_owned(),
            },
        };
        let before_snapshots = billing_row_snapshots(&p).await;
        let before_counts = billing_post_counts(&p).await;
        sqlx::raw_sql(
            "CREATE SEQUENCE billing_norefund_fault_seen; \
             CREATE FUNCTION billing_norefund_fault() RETURNS trigger LANGUAGE plpgsql AS $$ \
             BEGIN \
             PERFORM nextval('billing_norefund_fault_seen'); \
             RAISE EXCEPTION 'BILLING_NOREFUND_REPLACEMENT_POST_FAULT' USING ERRCODE='23514'; \
             RETURN NULL; END; $$; \
             CREATE CONSTRAINT TRIGGER billing_norefund_fault AFTER INSERT ON outbox_events \
             DEFERRABLE INITIALLY DEFERRED FOR EACH ROW \
             WHEN (NEW.command_id='billing-atomic-nr-post-001:replacement-post') \
             EXECUTE FUNCTION billing_norefund_fault()",
        )
        .execute(pool)
        .await
        .unwrap();
        let error = b.decide_correction(request()).await.unwrap_err();
        let reached: bool = sqlx::query_scalar("SELECT is_called FROM billing_norefund_fault_seen")
            .fetch_one(pool)
            .await
            .unwrap();
        assert!(reached, "failed before replacement post ({})", error.code);
        sqlx::raw_sql(
            "DROP TRIGGER billing_norefund_fault ON outbox_events; \
             DROP FUNCTION billing_norefund_fault(); DROP SEQUENCE billing_norefund_fault_seen",
        )
        .execute(pool)
        .await
        .unwrap();
        assert_eq!(billing_row_snapshots(&p).await, before_snapshots);
        assert_eq!(billing_post_counts(&p).await, before_counts);
        let mut committed = None;
        let mut committed_snapshots = None;
        for _ in 0..2 {
            let FinanceBillingCorrectionDecideResult::Posted(posted) =
                b.decide_correction(request()).await.unwrap()
            else {
                panic!("expected posted correction");
            };
            assert_eq!(posted.id, prepared.id);
            assert_eq!((posted.credited_minor, posted.refund_minor), (10000, 0));
            assert_eq!(posted.refund_id, None);
            assert_eq!(actor(&p, key.as_str()).await, "fixture-b");
            let obligations: i64 = sqlx::query_scalar(
                "SELECT count(*) FROM finance_refund_obligations WHERE company_id='company' \
                 AND billing_correction_id=$1",
            )
            .bind(&prepared.id)
            .fetch_one(pool)
            .await
            .unwrap();
            assert_eq!(obligations, 0);
            let observed = (
                posted.credit_journal_id,
                posted.replacement_bill_id,
                posted.refund_id,
                billing_post_counts(&p).await,
            );
            let snapshots = billing_row_snapshots(&p).await;
            if let Some(previous) = &committed {
                assert_eq!(previous, &observed);
                assert_eq!(committed_snapshots.as_ref(), Some(&snapshots));
            } else {
                assert_ne!(snapshots, before_snapshots);
                committed = Some(observed);
                committed_snapshots = Some(snapshots);
            }
        }
    })
    .await;
}

async fn billing_notification_counts(p: &review::Prepared) -> Vec<i64> {
    sqlx::query_scalar(
        "SELECT ARRAY[\
         (SELECT count(*) FROM money_transaction_snapshots),\
         (SELECT count(*) FROM finance_journals),\
         (SELECT count(*) FROM finance_journal_lines),\
         (SELECT count(*) FROM finance_invoices),\
         (SELECT count(*) FROM finance_business_billing_runs),\
         (SELECT count(*) FROM finance_refund_obligations),\
         (SELECT count(*) FROM staff_notifications),\
         (SELECT count(*) FROM inbox_events),\
         (SELECT count(*) FROM inbox_deliveries),\
         (SELECT count(*) FROM decision_evidence),\
         (SELECT count(*) FROM command_receipts),\
         (SELECT count(*) FROM audit_events WHERE command_id LIKE 'billing-notify-post-001%'),\
         (SELECT count(*) FROM outbox_events WHERE command_id LIKE 'billing-notify-post-001%')]",
    )
    .fetch_one(p.system.holdings[0].raw())
    .await
    .unwrap()
}

#[tokio::test]
async fn billing_entrypoints_rollback_notification_failure_and_retry_post() {
    review::account::with_system(|system| async move {
        let p = review::setup_with_finance(system, true).await;
        seed(&p).await;
        let pool = p.system.holdings[0].raw();
        sqlx::query(
            "INSERT INTO money_transaction_snapshots(company_id,source_type,source_id,amount_kind,transaction_date,currency,currency_scale,amount_units,usd_units,fx_rate_id,used_latest_fallback,captured_at) \
             VALUES('company','finance_invoice','inv-1','total','2026-01-15'::date,'THB',2,10000,5000,'rate',false,1)",
        )
        .execute(pool)
        .await
        .unwrap();
        let b = backend(&p);
        let prepared = b
            .prepare_correction(FinanceBillingCorrectionPrepareRequest {
                host: "acme.example.test",
                holding_slug: "acme",
                headers: &headers(p.maker_token.expose(), "finance-fixture-a", Some("7")),
                key: &CommandKey::new("billing-notify-prep-001").unwrap(),
                bill_id: "bill-1",
                input: correction_input(),
            })
            .await
            .unwrap();
        let reviewer = headers(p.reviewer_token.expose(), "finance-fixture-b", Some("7"));
        let key = CommandKey::new("billing-notify-post-001").unwrap();
        let request = || FinanceBillingCorrectionDecideRequest {
            host: "acme.example.test",
            holding_slug: "acme",
            headers: &reviewer,
            key: &key,
            correction_id: &prepared.id,
            action: "post",
            input: BillingCorrectionDecisionInput {
                expected_version: 1,
                reason: "Reviewed and approved".to_owned(),
            },
        };
        let before = billing_notification_counts(&p).await;
        let refund_id = format!("refund-{}", prepared.id);
        sqlx::raw_sql(
            "INSERT INTO assignments(id,user_id,role,modules_json,company_id,branch_id,valid_from,valid_until,revoked_at,version,scope_kind,scope_node_id) \
             VALUES('finance-fixture-c','fixture-c','finance_approver','[]','company',NULL,0,9999999999999,NULL,1,'holding',NULL)",
        )
        .execute(pool)
        .await
        .unwrap();
        let refund_literal = refund_id.replace('\'', "''");
        sqlx::raw_sql(sqlx::AssertSqlSafe(format!(
            "CREATE SEQUENCE billing_notify_fault_seen; \
             CREATE FUNCTION billing_notify_fault() RETURNS trigger LANGUAGE plpgsql AS $$ \
             BEGIN \
             PERFORM nextval('billing_notify_fault_seen'); \
             RAISE EXCEPTION 'BILLING_REFUND_NOTIFICATION_FAULT' USING ERRCODE='23514'; \
             END; $$; \
             CREATE TRIGGER billing_notify_fault BEFORE INSERT ON staff_notifications \
             FOR EACH ROW WHEN (NEW.record_id='{refund_literal}' AND NEW.company_id='company') \
             EXECUTE FUNCTION billing_notify_fault()"
        )))
        .execute(pool)
        .await
        .unwrap();
        let error = b.decide_correction(request()).await.unwrap_err();
        let reached: bool = sqlx::query_scalar("SELECT is_called FROM billing_notify_fault_seen")
            .fetch_one(pool)
            .await
            .unwrap();
        assert!(reached, "failed before refund notification ({})", error.code);
        sqlx::raw_sql(
            "DROP TRIGGER billing_notify_fault ON staff_notifications; \
             DROP FUNCTION billing_notify_fault(); DROP SEQUENCE billing_notify_fault_seen",
        )
        .execute(pool)
        .await
        .unwrap();
        assert_eq!(billing_notification_counts(&p).await, before);
        let unchanged: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM finance_billing_corrections c,finance_invoices i \
             WHERE c.id=$1 AND c.status='draft' AND c.version=1 AND i.id='inv-1' \
             AND i.status='partially_paid' AND i.version=2 \
             AND i.outstanding_minor=6000 AND i.base_outstanding_minor=6000)",
        )
        .bind(&prepared.id)
        .fetch_one(pool)
        .await
        .unwrap();
        assert!(unchanged);
        let obligations: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM finance_refund_obligations WHERE company_id='company' \
             AND (id=$1 OR billing_correction_id=$2)",
        )
        .bind(&refund_id)
        .bind(&prepared.id)
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(obligations, 0);
        let notifications: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM staff_notifications WHERE record_id=$1 \
             OR id LIKE 'billing-notify-post-001-%'",
        )
        .bind(&refund_id)
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(notifications, 0);
        let receipts: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM command_receipts WHERE command_id='billing-notify-post-001'",
        )
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(receipts, 0);
        let audit: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM audit_events WHERE command_id='billing-notify-post-001'",
        )
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(audit, 0);
        let outbox: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM outbox_events WHERE command_id='billing-notify-post-001'",
        )
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(outbox, 0);
        let credit_journals: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM finance_journals WHERE source_type='business_billing_credit' AND source_id=$1",
        )
        .bind(&prepared.id)
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(credit_journals, 0);
        let replacements: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM finance_business_billing_runs WHERE parent_run_id='bill-1'",
        )
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(replacements, 0);
        let mut committed = None;
        for _ in 0..2 {
            let FinanceBillingCorrectionDecideResult::Posted(posted) =
                b.decide_correction(request()).await.unwrap()
            else {
                panic!("expected posted correction");
            };
            assert_eq!(posted.id, prepared.id);
            assert_eq!(posted.status, "posted");
            assert_eq!(posted.version, 2);
            assert_eq!((posted.credited_minor, posted.refund_minor), (6000, 4000));
            assert_eq!(posted.refund_id.as_deref(), Some(refund_id.as_str()));
            assert_eq!(actor(&p, key.as_str()).await, "fixture-b");
            let reversals: i64 = sqlx::query_scalar(
                "SELECT count(*) FROM money_transaction_snapshots WHERE company_id='company' \
                 AND source_type='finance_billing_correction' AND source_id=$1 \
                 AND amount_kind='credit_total' AND amount_units=-10000 AND usd_units=-5000 AND fx_rate_id='rate' \
                 AND original_source_type='finance_invoice' AND original_source_id='inv-1' \
                 AND original_amount_kind='total'",
            )
            .bind(&prepared.id)
            .fetch_one(pool)
            .await
            .unwrap();
            assert_eq!(reversals, 1);
            let notify: Vec<(String, String)> = sqlx::query_as(
                "SELECT id,message FROM staff_notifications WHERE company_id='company' \
                 AND record_type='refund' AND record_id=$1 ORDER BY user_id",
            )
            .bind(&refund_id)
            .fetch_all(pool)
            .await
            .unwrap();
            assert_eq!(
                notify,
                vec![(
                    "billing-notify-post-001-fixture-c".to_owned(),
                    "Reviewed billing credit requires independent refund beneficiary approval".to_owned(),
                )]
            );
            let observed = (
                posted.credit_journal_id,
                posted.replacement_bill_id,
                posted.refund_id,
                billing_notification_counts(&p).await,
            );
            if let Some(previous) = &committed {
                assert_eq!(previous, &observed);
            } else {
                committed = Some(observed);
            }
        }
        let conflict = b
            .decide_correction(FinanceBillingCorrectionDecideRequest {
                host: "acme.example.test",
                holding_slug: "acme",
                headers: &reviewer,
                key: &key,
                correction_id: &prepared.id,
                action: "post",
                input: BillingCorrectionDecisionInput {
                    expected_version: 1,
                    reason: "Different reviewed reason".to_owned(),
                },
            })
            .await
            .unwrap_err();
        assert_eq!(conflict.kind, FailureKind::Conflict);
        assert_eq!(conflict.code, "IDEMPOTENCY_CONFLICT");
        let invoice: (String, i64) = sqlx::query_as(
            "SELECT status,outstanding_minor FROM finance_invoices WHERE id='inv-1'",
        )
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(invoice, ("paid".to_owned(), 0));
        let obligation: (String, i64, i64, String) = sqlx::query_as(
            "SELECT direction,amount_minor,outstanding_minor,billing_correction_id \
             FROM finance_refund_obligations WHERE company_id='company' AND id=$1",
        )
        .bind(&refund_id)
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(
            obligation,
            ("outgoing".to_owned(), 4000, 4000, prepared.id.clone())
        );
        let receipts: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM command_receipts WHERE command_id='billing-notify-post-001'",
        )
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(receipts, 1);
        let audit: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM audit_events WHERE command_id='billing-notify-post-001'",
        )
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(audit, 1);
        let outbox: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM outbox_events WHERE command_id='billing-notify-post-001'",
        )
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(outbox, 1);
        let obligations: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM finance_refund_obligations WHERE company_id='company' AND id=$1",
        )
        .bind(&refund_id)
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(obligations, 1);
    })
    .await;
}
