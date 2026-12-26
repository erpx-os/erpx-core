#![allow(dead_code)]
#[path = "../../support/finance/review-composition.rs"]
mod review;

use erpx_commerce_server::public::native_commerce_read_sql::read_statement;
use erpx_finance_server::public::finance_withholding_command::{
    PrepareWithholding, WithholdingAllocationInput, WithholdingCommandActor,
    WithholdingCommandFacts, WithholdingCreditGuardPort, WithholdingLineInput,
    WithholdingPorts, WithholdingPrepareInput, WithholdingPrepareResult,
    lock_finance_withholding_command_sources, prepare_withholding_assessment,
};
use erpx_platform_runtime_server::public::postgres::{DatabasePool, PgTransactionError};
use erpx_platform_shared_server::public::{BusinessError, Clock as _, CommandKey, FailureKind};
use sqlx::{Connection as _, PgConnection, Row as _};
use std::future::Future;
use std::pin::Pin;

const PAYMENT: &str = "wht-payment-0001";
const INVOICE: &str = "wht-bill-0001";
const LINE: &str = "wht-line-0001";
const PAYER: &str = "wht-payer-identity";
const PAYEE: &str = "wht-payee-identity";
const LIABILITY: &str = "wht-liability";
const PREPARE_KEY: &str = "wht-prepare-0001";
const DENY_KEY: &str = "wht-deny-0001";

fn lease() {
    assert!(
        std::env::var("ERPX_TEST_ADMIN_URL").is_ok_and(|url| !url.trim().is_empty()),
        "leased PostgreSQL required: ERPX_TEST_ADMIN_URL must be set"
    );
}

fn unavailable() -> PgTransactionError<BusinessError> {
    PgTransactionError::Business(BusinessError::new(
        FailureKind::Unavailable,
        "FINANCE_WITHHOLDING_COMMAND_UNAVAILABLE",
        "The withholding command is unavailable.",
    ))
}

fn dollar_binds(sql: &str) -> String {
    let mut out = String::with_capacity(sql.len() + 4);
    let mut position = 0usize;
    for ch in sql.chars() {
        if ch == '?' {
            position += 1;
            out.push('$');
            out.push_str(&position.to_string());
        } else {
            out.push(ch);
        }
    }
    out
}

struct CommerceReturnCreditGuard;

impl WithholdingCreditGuardPort for CommerceReturnCreditGuard {
    fn credit_guard_ok<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        _actor: &'a WithholdingCommandActor,
        _command: &'a CommandKey,
        invoice_id: &'a str,
    ) -> Pin<Box<dyn Future<Output = Result<bool, PgTransactionError<BusinessError>>> + Send + 'a>>
    {
        Box::pin(async move {
            let plan = read_statement("commerce_rd_guard_return_invoice_unrejected")
                .ok_or_else(unavailable)?;
            if plan.bind_count != 1 {
                return Err(unavailable());
            }
            let sql = format!("SELECT ({})", dollar_binds(plan.sql));
            sqlx::query_scalar::<_, bool>(sqlx::AssertSqlSafe(sql.as_str()))
                .bind(invoice_id)
                .fetch_one(&mut *connection)
                .await
                .map_err(|_| unavailable())
        })
    }
}

fn actor() -> WithholdingCommandActor {
    WithholdingCommandActor {
        user_id: "fixture-a".to_owned(),
        assignment_id: "finance-fixture-a".to_owned(),
        role: "custom_finance_review".to_owned(),
        authority: None,
        iam: None,
        company_id: "company".to_owned(),
        holding_id: "h001".to_owned(),
        branch_id: None,
        department_id: None,
    }
}

fn facts() -> WithholdingCommandFacts {
    WithholdingCommandFacts {
        has_write_permission: true,
        purchased: true,
        enforcement_disabled: false,
        ..Default::default()
    }
}

fn prepare_input() -> WithholdingPrepareInput {
    WithholdingPrepareInput {
        expected_version: 1,
        payer_identity_id: PAYER.to_owned(),
        payee_identity_id: PAYEE.to_owned(),
        liability_account_id: LIABILITY.to_owned(),
        filing_mode: Some("ordinary".to_owned()),
        rule_pack_version: "TH-WHT-2026-10-03-r1".to_owned(),
        classification_evidence:
            "Independent synthetic contract CT-WHT-1 classifies installation services.".to_owned(),
        allocations: vec![WithholdingAllocationInput {
            invoice_id: INVOICE.to_owned(),
            amount: "2675.00".to_owned(),
        }],
        lines: vec![WithholdingLineInput {
            invoice_id: INVOICE.to_owned(),
            source_line_id: LINE.to_owned(),
            category: "service".to_owned(),
            contract_ref: "CT-WHT-1".to_owned(),
            contract_total: "2500.00".to_owned(),
        }],
    }
}

async fn seed(pool: &DatabasePool) {
    sqlx::raw_sql(
        "INSERT INTO finance_parties(id,company_id,kind,code,name,currency,status,version,created_at,updated_at)VALUES\
         ('wht-supplier','company','supplier','SUP-WHT','Synthetic withholding supplier','THB','active',1,0,0) ON CONFLICT DO NOTHING;\
         INSERT INTO finance_accounts(id,company_id,chart_id,code,name,category,currency,is_control,control_kind,status,version,created_at,updated_at)VALUES\
         ('wht-bank','company','chart','1000','Operating bank','asset','THB',1,'bank','active',1,0,0),\
         ('wht-ap','company','chart','2100','Trade payables','liability','THB',1,'payable','active',1,0,0),\
         ('wht-liability','company','chart','2190','Withholding tax payable','liability','THB',0,'none','active',1,0,0),\
         ('wht-expense','company','chart','5000','Operating expenses','expense','THB',0,'none','active',1,0,0),\
         ('wht-vat-in','company','chart','1300','Input VAT','asset','THB',0,'none','active',1,0,0) ON CONFLICT DO NOTHING;\
         INSERT INTO attachment_sets(id,company_id,target_type,target_id,component_kind,purpose_key,expected_target_version,policy_version,classification,audience_json,state,created_by,created_at,updated_at)VALUES\
         ('wht-signer-set','company','finance_tax_identity','wht-payer-identity','record','signer_signature',1,1,'restricted','[]','draft','fixture-a',0,0) ON CONFLICT DO NOTHING;\
         INSERT INTO attachment_links(id,set_id,caption,state,created_by,created_at,expires_at)VALUES\
         ('wht-signer-link','wht-signer-set','Synthetic signer signature.','draft','fixture-a',0,9000000000000) ON CONFLICT DO NOTHING;\
         INSERT INTO upload_intents(id,owner_type,owner_id,purpose,original_name,media_type,declared_bytes,actual_bytes,checksum_sha256,staging_key,final_key,revision,status,created_by,expires_at,created_at,updated_at,owner_version,attachment_set_id,attachment_link_id,company_id,quarantine_key)VALUES\
         ('wht-signer-upload','finance_tax_identity','wht-payer-identity','signer_signature','synthetic-signer.png','image/png',100,100,'0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef','synthetic/wht/signer-1-staging.png','synthetic/wht/signer-1.png',1,'ready','fixture-a',9000000000000,0,0,1,'wht-signer-set','wht-signer-link','company','synthetic/wht/signer-1-staging.png') ON CONFLICT DO NOTHING;\
         INSERT INTO attachments(id,upload_id,owner_type,owner_id,purpose,object_key,revision,original_name,media_type,bytes,checksum_sha256,created_by,created_at,company_id)VALUES\
         ('wht-signer-source','wht-signer-upload','finance_tax_identity','wht-payer-identity','signer_signature','synthetic/wht/signer-1.png',1,'synthetic-signer.png','image/png',100,'0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef','fixture-a',0,'company') ON CONFLICT DO NOTHING;\
         UPDATE attachment_links SET attachment_id='wht-signer-source',upload_intent_id='wht-signer-upload' WHERE id='wht-signer-link';\
         INSERT INTO finance_tax_identities(id,company_id,party_id,legal_name,tax_id,address,branch_code,entity_kind,vat_registered,vat_registration_evidence,effective_from,effective_to,signer_name,signer_authority,signature_link_id,signature_sha256,signature_media_type,signature_data_uri,rule_pack_version,evidence_ref,status,created_by,reviewed_by,review_reason,reviewed_at,version,created_at,updated_at)VALUES\
         ('wht-payer-identity','company',NULL,'Synthetic Payer Company Limited','0999999999991','99 Synthetic Road, Bangkok 10000','00000','domestic_company',true,'Synthetic reviewed VAT registration for engineering assertions.','2026-01-01','2026-12-31','Synthetic Signer','Synthetic authorized payer signature evidence.','wht-signer-link','0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef','image/png','data:image/png;base64,c3ludGhldGljLXNpZ25hdHVyZQ==','TH-WHT-2026-10-03-r1','Synthetic tax identity; no real taxpayer data.','approved','fixture-a','fixture-b','Independent synthetic review.',1,3,0,0),\
         ('wht-payee-identity','company','wht-supplier','Synthetic Supplier Company Limited','0888888888881','98 Synthetic Road, Bangkok 10000','00000','domestic_company',true,'Synthetic reviewed VAT registration for engineering assertions.','2026-01-01','2026-12-31',NULL,NULL,NULL,NULL,NULL,NULL,'TH-WHT-2026-10-03-r1','Synthetic tax identity; no real taxpayer data.','approved','fixture-a','fixture-b','Independent synthetic review.',1,2,0,0) ON CONFLICT DO NOTHING;\
         INSERT INTO finance_journals(id,company_id,chart_id,period_id,journal_number,entry_date,currency,fx_rate_micros,source_type,source_id,memo,status,is_opening,version,created_by,posted_by,posted_at,created_at,updated_at)VALUES\
         ('wht-journal-0001','company','chart','period','WHT-J-0001','2026-01-10','THB',1000000,'invoice','wht-bill-0001','Synthetic payable posting','posted',0,1,'fixture-a','fixture-b',0,0,0) ON CONFLICT DO NOTHING;\
         INSERT INTO finance_journal_lines(id,journal_id,account_id,description,debit_minor,credit_minor,base_debit_minor,base_credit_minor,ordinal)VALUES\
         ('wht-jl-1','wht-journal-0001','wht-expense','Synthetic installation services',250000,0,250000,0,0),\
         ('wht-jl-2','wht-journal-0001','wht-vat-in','Synthetic input VAT',17500,0,17500,0,1),\
         ('wht-jl-3','wht-journal-0001','wht-ap','Synthetic payable',0,267500,0,267500,2) ON CONFLICT DO NOTHING;\
         INSERT INTO finance_invoices(id,company_id,party_id,kind,invoice_number,invoice_date,due_date,currency,subtotal_minor,tax_minor,total_minor,outstanding_minor,base_total_minor,base_outstanding_minor,fx_rate_micros,tax_code,debit_account_id,credit_account_id,tax_account_id,source_type,status,version,line_mode,line_revision,created_by,created_at,updated_at)VALUES\
         ('wht-bill-0001','company','wht-supplier','payable','WHT-BILL-1','2026-01-02','2026-02-01','THB',250000,17500,267500,267500,267500,267500,1000000,'VAT7','wht-expense','wht-ap','wht-vat-in','standalone','draft',1,'native_lines',1,'fixture-a',0,0) ON CONFLICT DO NOTHING;\
         INSERT INTO finance_invoice_line_versions(id,company_id,invoice_id,source_version,ordinal,description,quantity_millis,unit_price_minor,tax_bps,subtotal_minor,tax_minor,total_minor,currency,account_id,tax_account_id,source_snapshot_json,origin_kind,created_by,created_at)VALUES\
         ('wht-line-0001','company','wht-bill-0001',1,0,'Synthetic installation services',1000,250000,700,250000,17500,267500,'THB','wht-expense','wht-vat-in','{\"invoiceId\":\"wht-bill-0001\",\"schema\":\"synthetic\"}','native_line','fixture-a',0) ON CONFLICT DO NOTHING;\
         UPDATE finance_invoices SET status='posted',journal_id='wht-journal-0001',approved_by='fixture-b',version=2 WHERE id='wht-bill-0001';\
         INSERT INTO finance_payments(id,company_id,party_id,kind,payment_number,payment_date,currency,amount_minor,outstanding_minor,bank_account,status,journal_id,version,created_by,created_at,updated_at)VALUES\
         ('wht-payment-0001','company','wht-supplier','payment','WHT-PAY-1','2026-01-15','THB',267500,267500,'wht-bank','draft',NULL,1,'fixture-a',0,0) ON CONFLICT DO NOTHING;",
    )
    .execute(pool.raw())
    .await
    .unwrap();
}

type PrepareOutcome = Result<WithholdingPrepareResult, PgTransactionError<BusinessError>>;

async fn prepare(
    p: &review::Prepared,
    key: &str,
    command_facts: &WithholdingCommandFacts,
) -> PrepareOutcome {
    let command_actor = actor();
    let input = prepare_input();
    let guard = CommerceReturnCreditGuard;
    let ports = WithholdingPorts {
        commerce_lines: None,
        credit_guard: Some(&guard),
    };
    let mut connection = p.pool.raw().acquire().await.unwrap();
    let mut tx = connection
        .begin_with("BEGIN ISOLATION LEVEL SERIALIZABLE")
        .await
        .unwrap();
    lock_finance_withholding_command_sources(&mut *tx)
        .await
        .unwrap();
    let result = prepare_withholding_assessment(
        &mut *tx,
        PrepareWithholding {
            actor: &command_actor,
            facts: command_facts,
            command: &CommandKey::new(key).unwrap(),
            payment_id: PAYMENT,
            input: &input,
            now: p.system.scenario.clock.now().get(),
            ports: &ports,
        },
    )
    .await;
    match result {
        Ok(value) => {
            tx.commit().await.unwrap();
            Ok(value)
        }
        Err(error) => {
            tx.rollback().await.unwrap();
            Err(error)
        }
    }
}

async fn count(p: &review::Prepared, sql: &'static str, key: &str) -> i64 {
    sqlx::query_scalar(sql)
        .bind(key)
        .fetch_one(p.pool.raw())
        .await
        .unwrap()
}

#[tokio::test]
async fn withholding_prepare_replays_and_denied_actor_writes_nothing() {
    lease();
    review::account::with_system(|system| async move {
        let p = review::setup(system).await;
        seed(&p.pool).await;

        let denied_facts = WithholdingCommandFacts {
            has_write_permission: false,
            purchased: true,
            enforcement_disabled: false,
            ..Default::default()
        };
        let denied = prepare(&p, DENY_KEY, &denied_facts).await;
        match denied {
            Err(PgTransactionError::Business(error)) => {
                assert_eq!(error.code, "PERMISSION_REQUIRED")
            }
            other => panic!("expected PERMISSION_REQUIRED, got {other:?}"),
        }
        assert_eq!(
            count(
                &p,
                "SELECT count(*) FROM finance_withholding_assessments WHERE payment_id=$1",
                PAYMENT
            )
            .await,
            0
        );
        assert_eq!(
            count(&p, "SELECT count(*) FROM command_receipts WHERE command_id=$1", DENY_KEY).await,
            0
        );
        assert_eq!(
            count(&p, "SELECT count(*) FROM outbox_events WHERE command_id=$1", DENY_KEY).await,
            0
        );

        let created = prepare(&p, PREPARE_KEY, &facts()).await.unwrap();
        assert_eq!(created.id, "withholding-wht-prepare-0001");
        assert_eq!(created.status, "draft");
        assert_eq!(created.version, 1);
        assert_eq!(created.income_minor, 250000);
        assert_eq!(created.tax_minor, 7500);
        assert_eq!(created.net_bank_minor, 260000);

        let assessment = sqlx::query(
            "SELECT company_id,payment_id,payment_version,payer_identity_id,payer_identity_version,\
             payee_identity_id,payee_identity_version,liability_account_id,liability_account_version,\
             payment_date,form_kind,gross_minor,income_minor,tax_minor,status,prepared_by,version \
             FROM finance_withholding_assessments WHERE id=$1",
        )
        .bind(&created.id)
        .fetch_one(p.pool.raw())
        .await
        .unwrap();
        assert_eq!(assessment.try_get::<String, _>("company_id").unwrap(), "company");
        assert_eq!(assessment.try_get::<String, _>("payment_id").unwrap(), PAYMENT);
        assert_eq!(assessment.try_get::<i64, _>("payment_version").unwrap(), 1);
        assert_eq!(assessment.try_get::<String, _>("payer_identity_id").unwrap(), PAYER);
        assert_eq!(assessment.try_get::<i64, _>("payer_identity_version").unwrap(), 3);
        assert_eq!(assessment.try_get::<String, _>("payee_identity_id").unwrap(), PAYEE);
        assert_eq!(assessment.try_get::<i64, _>("payee_identity_version").unwrap(), 2);
        assert_eq!(assessment.try_get::<String, _>("liability_account_id").unwrap(), LIABILITY);
        assert_eq!(assessment.try_get::<i64, _>("liability_account_version").unwrap(), 1);
        assert_eq!(assessment.try_get::<String, _>("payment_date").unwrap(), "2026-01-15");
        assert_eq!(assessment.try_get::<String, _>("form_kind").unwrap(), "PND53");
        assert_eq!(assessment.try_get::<i64, _>("gross_minor").unwrap(), 267500);
        assert_eq!(assessment.try_get::<i64, _>("income_minor").unwrap(), 250000);
        assert_eq!(assessment.try_get::<i64, _>("tax_minor").unwrap(), 7500);
        assert_eq!(assessment.try_get::<String, _>("status").unwrap(), "draft");
        assert_eq!(assessment.try_get::<String, _>("prepared_by").unwrap(), "fixture-a");
        assert_eq!(assessment.try_get::<i64, _>("version").unwrap(), 1);

        let line = sqlx::query(
            "SELECT invoice_id,source_line_id,category,contract_ref,contract_total_minor,\
             allocated_gross_minor,prior_paid_gross_minor,original_income_minor,income_minor,\
             prior_withheld_minor,rate_bps::bigint rate_bps,tax_minor,ordinal::bigint ordinal \
             FROM finance_withholding_income_lines WHERE assessment_id=$1",
        )
        .bind(&created.id)
        .fetch_one(p.pool.raw())
        .await
        .unwrap();
        assert_eq!(line.try_get::<String, _>("invoice_id").unwrap(), INVOICE);
        assert_eq!(line.try_get::<String, _>("source_line_id").unwrap(), LINE);
        assert_eq!(line.try_get::<String, _>("category").unwrap(), "service");
        assert_eq!(line.try_get::<String, _>("contract_ref").unwrap(), "CT-WHT-1");
        assert_eq!(line.try_get::<i64, _>("contract_total_minor").unwrap(), 250000);
        assert_eq!(line.try_get::<i64, _>("allocated_gross_minor").unwrap(), 267500);
        assert_eq!(line.try_get::<i64, _>("prior_paid_gross_minor").unwrap(), 0);
        assert_eq!(line.try_get::<i64, _>("original_income_minor").unwrap(), 250000);
        assert_eq!(line.try_get::<i64, _>("income_minor").unwrap(), 250000);
        assert_eq!(line.try_get::<i64, _>("prior_withheld_minor").unwrap(), 0);
        assert_eq!(line.try_get::<i64, _>("rate_bps").unwrap(), 300);
        assert_eq!(line.try_get::<i64, _>("tax_minor").unwrap(), 7500);
        assert_eq!(line.try_get::<i64, _>("ordinal").unwrap(), 0);

        let receipt: (String, String, String) = sqlx::query_as(
            "SELECT operation,actor_id,record_id FROM command_receipts WHERE command_id=$1",
        )
        .bind(PREPARE_KEY)
        .fetch_one(p.pool.raw())
        .await
        .unwrap();
        assert_eq!(
            receipt,
            (
                "finance.withholding.prepare".to_owned(),
                "fixture-a".to_owned(),
                created.id.clone()
            )
        );
        let outbox: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM outbox_events WHERE command_id=$1 AND event_type=$2",
        )
        .bind(PREPARE_KEY)
        .bind("finance.withholding.prepare")
        .fetch_one(p.pool.raw())
        .await
        .unwrap();
        assert_eq!(outbox, 1);

        let replayed = prepare(&p, PREPARE_KEY, &facts()).await.unwrap();
        assert_eq!(replayed, created);
        assert_eq!(
            count(
                &p,
                "SELECT count(*) FROM finance_withholding_assessments WHERE payment_id=$1",
                PAYMENT
            )
            .await,
            1
        );
        assert_eq!(
            count(
                &p,
                "SELECT count(*) FROM finance_withholding_income_lines WHERE assessment_id=$1",
                &created.id
            )
            .await,
            1
        );
        assert_eq!(
            count(&p, "SELECT count(*) FROM command_receipts WHERE command_id=$1", PREPARE_KEY).await,
            1
        );
        assert_eq!(
            count(&p, "SELECT count(*) FROM outbox_events WHERE command_id=$1", PREPARE_KEY).await,
            1
        );
    })
    .await;
}
