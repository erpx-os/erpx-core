//! Native Finance period close over leased PostgreSQL, current Account/IAM
//! authority, immutable close checks/reconciliations, independent-person
//! controls and the caller-owned command receipt.
#![allow(dead_code)]
#[path = "../../support/finance/review-composition.rs"]
mod facts;
use erpx_files_server::public::business_evidence::{
    PgBusinessEvidenceFiles, PreparedBusinessEvidence, evidence_context, policy_fact,
};
use erpx_finance_server::public::period_close::*;
use erpx_finance_server::public::sales_invoice_create::SalesInvoiceCommandActor;
use erpx_platform_runtime_server::public::postgres::{DatabasePool, PgTransactionError};
use erpx_platform_shared_server::public::{BusinessError, CommandKey, CompanyId, TimestampMillis};
use erpx_records_server::public::business_evidence::{
    BusinessEvidenceRequest, prepare_business_evidence,
};
use facts::{account, setup};
use serde_json::Value;
use sqlx::PgConnection;

const NOW: i64 = 1_800_000_000_000;

struct CloseWorkpapers {
    company: CompanyId,
    actor_id: String,
    now: i64,
}

impl CloseWorkpapers {
    fn new(actor: &SalesInvoiceCommandActor) -> Self {
        Self {
            company: CompanyId::new(actor.company_id.clone()).unwrap(),
            actor_id: actor.user_id.clone(),
            now: NOW,
        }
    }
}

impl PgPeriodCloseEvidence for CloseWorkpapers {
    type Prepared = PreparedBusinessEvidence;

    async fn prepare(
        &mut self,
        c: &mut PgConnection,
        request: PeriodCloseEvidenceRequest,
    ) -> Result<Self::Prepared, PgTransactionError<BusinessError>> {
        let mut port = PgBusinessEvidenceFiles::new(
            c,
            self.company.clone(),
            self.actor_id.clone(),
            None,
            None,
            vec![policy_fact(
                PERIOD_CLOSE_WORKPAPER_TARGET_TYPE,
                PERIOD_CLOSE_WORKPAPER_PURPOSE_KEY,
                &[PERIOD_CLOSE_WORKPAPER_COMPONENT_KIND],
                1,
            )],
            TimestampMillis::new(self.now),
        );
        Ok(prepare_business_evidence(
            &mut port,
            BusinessEvidenceRequest {
                attachment_set_ids: request.set_ids,
                target_types: vec![PERIOD_CLOSE_WORKPAPER_TARGET_TYPE.into()],
                contexts: vec![evidence_context(
                    PERIOD_CLOSE_WORKPAPER_PURPOSE_KEY,
                    PERIOD_CLOSE_WORKPAPER_COMPONENT_KIND,
                    Some(PERIOD_CLOSE_WORKPAPER_COMPONENT_REF),
                )],
                target_id: request.target_id,
                expected_target_version: request.expected_target_version,
                command_id: request.command_id,
                binding_type: request.binding_type,
                binding_id: request.binding_id,
                linked_transit_id: None,
                linked_transit_version: None,
            },
        )
        .await?
        .expect("nonempty close workpapers"))
    }

    async fn require_current(
        &mut self,
        c: &mut PgConnection,
        prepared: &Self::Prepared,
    ) -> Result<(), PgTransactionError<BusinessError>> {
        PgBusinessEvidenceFiles::new(
            c,
            self.company.clone(),
            self.actor_id.clone(),
            None,
            None,
            Vec::new(),
            TimestampMillis::new(self.now),
        )
        .require_current(prepared)
        .await
    }
}

fn actor(user: &str, assignment: &str) -> SalesInvoiceCommandActor {
    SalesInvoiceCommandActor {
        user_id: user.into(),
        assignment_id: assignment.into(),
        role: "custom_finance_review".into(),
        session_id: format!("session-{user}"),
        revision: 7,
        assignment_version: 3,
        company_id: "company".into(),
        branch_id: None,
        department_id: None,
        scope_kind: "holding".into(),
        scope_node_id: "company".into(),
        iam_json: "{}".into(),
    }
}

fn actor_for(company: &str) -> SalesInvoiceCommandActor {
    let mut actor = actor("fixture-a", "finance-fixture-a");
    actor.company_id = company.into();
    actor
}

async fn seed(pool: &DatabasePool) {
    sqlx::raw_sql(
        "INSERT INTO finance_accounts(id,company_id,chart_id,code,name,category,currency,is_control,control_kind,status,version,created_at,updated_at)VALUES\
         ('close-ar','company','chart','1100','Trade receivables','asset','THB',1,'receivable','active',1,0,0),\
         ('close-ap','company','chart','2100','Trade payables','liability','THB',1,'payable','active',1,0,0),\
         ('close-bank','company','chart','1000','Bank','asset','THB',1,'bank','active',1,0,0) ON CONFLICT DO NOTHING;\
         INSERT INTO finance_bank_statements(id,company_id,bank_account,statement_number,statement_date,opening_minor,closing_minor,closing_fx_rate_micros,base_closing_minor,source_hash,status,version,imported_by,created_at)VALUES\
         ('close-statement','company','close-bank','ST-CLOSE','2026-01-31',0,0,1000000,0,'close-hash','imported',1,'fixture-a',0) ON CONFLICT DO NOTHING;\
         INSERT INTO upload_intents(id,owner_type,owner_id,purpose,original_name,media_type,declared_bytes,staging_key,status,created_by,expires_at,created_at,updated_at)VALUES\
         ('close-upload-1','holding','company','delivery','workpaper.png','image/png',10,'close-staging-1','ready','fixture-a',4102444800000,0,0),\
         ('close-upload-2','holding','company','delivery','workpaper-2.png','image/png',10,'close-staging-2','ready','fixture-a',4102444800000,0,0),\
         ('close-upload-3','holding','company','delivery','workpaper-3.png','image/png',10,'close-staging-3','ready','fixture-a',4102444800000,0,0);\
         INSERT INTO attachments(id,upload_id,owner_type,owner_id,purpose,object_key,revision,original_name,media_type,bytes,checksum_sha256,created_by,created_at,company_id,detected_media_type,source_state,scanned_at,scanner_definition_at)VALUES\
         ('close-attachment-1','close-upload-1','holding','company','delivery','close-original-1',1,'workpaper.png','image/png',10,repeat('c',64),'fixture-a',0,'company','image/png','available',1,1),\
         ('close-attachment-2','close-upload-2','holding','company','delivery','close-original-2',1,'workpaper-2.png','image/png',10,repeat('d',64),'fixture-a',0,'company','image/png','available',1,1),\
         ('close-attachment-3','close-upload-3','holding','company','delivery','close-original-3',1,'workpaper-3.png','image/png',10,repeat('e',64),'fixture-a',0,'company','image/png','available',1,1);\
         INSERT INTO attachment_sets(id,company_id,branch_id,department_id,target_type,target_id,component_kind,component_ref,purpose_key,expected_target_version,policy_version,classification,audience_json,required_count,max_files,state,created_by,created_at,updated_at)VALUES\
         ('close-set','company',NULL,NULL,'finance_period','period','action','close-approval','close_workpaper',1,1,'confidential','[]',1,50,'draft','fixture-a',0,0),\
         ('close-set-target','company',NULL,NULL,'finance_period','other-period','action','close-approval','close_workpaper',1,1,'confidential','[]',1,50,'draft','fixture-a',0,0),\
         ('close-set-version','company',NULL,NULL,'finance_period','period','action','close-approval','close_workpaper',2,1,'confidential','[]',1,50,'draft','fixture-a',0,0),\
         ('close-set-short','company',NULL,NULL,'finance_period','period','action','close-approval','close_workpaper',1,1,'confidential','[]',2,50,'draft','fixture-short',0,0),\
         ('close-set-foreign','company-2',NULL,NULL,'finance_period','period','action','close-approval','close_workpaper',1,1,'confidential','[]',1,50,'draft','fixture-a',0,0);\
         INSERT INTO attachment_links(id,set_id,attachment_id,state,created_by,created_at,expires_at)VALUES\
         ('close-link','close-set','close-attachment-1','draft','fixture-a',0,4102444800000),\
         ('close-link-short','close-set-short','close-attachment-2','draft','fixture-a',0,4102444800000);",
    )
    .execute(pool.raw())
    .await
    .unwrap();
}

async fn begin(
    pool: &DatabasePool,
    actor: &SalesInvoiceCommandActor,
    key: &str,
) -> Result<PeriodCloseResult, PgTransactionError<BusinessError>> {
    let mut tx = pool.raw().begin().await.unwrap();
    let result = begin_period_close(
        &mut tx,
        actor,
        &CommandKey::new(key).unwrap(),
        "period",
        NOW,
    )
    .await;
    match result {
        Ok(value) => {
            tx.commit().await.unwrap();
            Ok(value)
        }
        Err(error) => {
            let _ = tx.rollback().await;
            Err(error)
        }
    }
}

async fn cancel(
    pool: &DatabasePool,
    actor: &SalesInvoiceCommandActor,
    key: &str,
    input: &PeriodCloseCancelInput,
    can_approve: bool,
) -> Result<PeriodCloseResult, PgTransactionError<BusinessError>> {
    let mut tx = pool.raw().begin().await.unwrap();
    let result = cancel_period_close(
        &mut tx,
        actor,
        &CommandKey::new(key).unwrap(),
        "period",
        input,
        can_approve,
        NOW,
    )
    .await;
    match result {
        Ok(value) => {
            tx.commit().await.unwrap();
            Ok(value)
        }
        Err(error) => {
            let _ = tx.rollback().await;
            Err(error)
        }
    }
}

async fn close(
    pool: &DatabasePool,
    actor: &SalesInvoiceCommandActor,
    key: &str,
    input: &PeriodCloseProofInput,
    can_approve: bool,
) -> Result<PeriodCloseResult, PgTransactionError<BusinessError>> {
    let mut tx = pool.raw().begin().await.unwrap();
    let mut evidence = CloseWorkpapers::new(actor);
    let command = CommandKey::new(key).unwrap();
    let result = close_period_with_evidence(ClosePeriodWithEvidenceParams {
        c: &mut tx,
        actor,
        command: &command,
        period_id: "period",
        input,
        can_approve,
        now: NOW,
        evidence: &mut evidence,
    })
    .await;
    match result {
        Ok(value) => {
            tx.commit().await.unwrap();
            Ok(value)
        }
        Err(error) => {
            let _ = tx.rollback().await;
            Err(error)
        }
    }
}

async fn reopen(
    pool: &DatabasePool,
    actor: &SalesInvoiceCommandActor,
    key: &str,
    input: &PeriodCloseProofInput,
    can_approve: bool,
) -> Result<PeriodCloseResult, PgTransactionError<BusinessError>> {
    let mut tx = pool.raw().begin().await.unwrap();
    let result = reopen_period(
        &mut tx,
        actor,
        &CommandKey::new(key).unwrap(),
        "period",
        input,
        can_approve,
        NOW,
    )
    .await;
    match result {
        Ok(value) => {
            tx.commit().await.unwrap();
            Ok(value)
        }
        Err(error) => {
            let _ = tx.rollback().await;
            Err(error)
        }
    }
}

async fn workspace(
    pool: &DatabasePool,
    actor: &SalesInvoiceCommandActor,
) -> Result<PeriodCloseWorkspace, PgTransactionError<BusinessError>> {
    let mut c = pool.raw().acquire().await.unwrap();
    read_period_close(&mut c, actor, "period").await
}

fn proof(version: i64) -> PeriodCloseProofInput {
    PeriodCloseProofInput {
        proof: "Reviewed close workpapers".into(),
        expected_version: Some(version),
        attachment_set_ids: Vec::new(),
    }
}

fn assert_business<T: std::fmt::Debug>(
    result: Result<T, PgTransactionError<BusinessError>>,
    code: &str,
) {
    match result {
        Err(PgTransactionError::Business(error)) => assert_eq!(error.code, code),
        other => panic!("expected {code}, got {other:?}"),
    }
}

#[tokio::test]
async fn period_close_begin_close_reopen_and_read_retain_evidence() {
    account::with_system(|system| async move {
        let p = setup(system).await;
        let pool = &p.system.holdings[0];
        seed(pool).await;
        let maker = actor("fixture-a", "finance-fixture-a");
        let reviewer = actor("fixture-b", "finance-fixture-b");

        let begun = begin(pool, &maker, "close-begin-1").await.unwrap();
        assert_eq!(begun.state, "closing");
        assert_eq!(begun.version, 1);
        assert!(!begun.reconciliation_hash.is_empty());
        assert_eq!(begun.reconciliations.len(), 3);

        let workspace = {
            let mut c = pool.raw().acquire().await.unwrap();
            read_period_close(&mut c, &maker, "period").await.unwrap()
        };
        assert_eq!(workspace.period["state"], "closing");
        assert_eq!(workspace.period["close_version"], 1);
        assert_eq!(workspace.blockers, 0);
        assert!(workspace.reconciliation_ready);
        assert!(workspace.reconciliations.iter().all(|row| row.difference_minor == 0));

        let stored: (i64, String, i64) = sqlx::query_as(
            "SELECT (SELECT COUNT(*) FROM finance_close_checks WHERE company_id='company' AND period_id='period'),\
             COALESCE((SELECT reconciliation_hash FROM finance_periods WHERE id='period'),''),\
             (SELECT close_version FROM finance_periods WHERE id='period')",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(stored.0, 5);
        assert_eq!(stored.1, begun.reconciliation_hash);
        assert_eq!(stored.2, 1);

        let closed = close(pool, &reviewer, "close-approve-1", &proof(1), true)
            .await
            .unwrap();
        assert_eq!(closed.state, "closed");
        assert_eq!(closed.version, 2);
        let (state, closed_by): (String, String) = sqlx::query_as(
            "SELECT state,COALESCE(closed_by,'') FROM finance_periods WHERE id='period'",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(state, "closed");
        assert_eq!(closed_by, "fixture-b");

        let reopened = reopen(pool, &maker, "close-reopen-1", &proof(2), true)
            .await
            .unwrap();
        assert_eq!(reopened.state, "open");
        assert_eq!(reopened.version, 3);
        let (state, version): (String, i64) = sqlx::query_as(
            "SELECT state,close_version FROM finance_periods WHERE id='period'",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(state, "open");
        assert_eq!(version, 3);
    })
    .await;
}

#[tokio::test]
async fn period_close_rejects_unmatched_bank_and_wrong_version() {
    account::with_system(|system| async move {
        let p = setup(system).await;
        let pool = &p.system.holdings[0];
        seed(pool).await;
        sqlx::query(
            "INSERT INTO finance_bank_transactions(id,statement_id,company_id,transaction_date,external_id,description,amount_minor,currency,match_status) \
             VALUES('close-unmatched','close-statement','company','2026-01-15','TX-1','Unmatched',100,'THB','unmatched')",
        )
        .execute(pool.raw())
        .await
        .unwrap();
        let maker = actor("fixture-a", "finance-fixture-a");
        assert_business(begin(pool, &maker, "close-begin-blocked").await, "CLOSE_NOT_READY");

        sqlx::query("DELETE FROM finance_bank_transactions WHERE id='close-unmatched'")
            .execute(pool.raw())
            .await
            .unwrap();
        let begun = begin(pool, &maker, "close-begin-2").await.unwrap();
        assert_eq!(begun.version, 1);
        assert_business(
            cancel(
                pool,
                &maker,
                "close-cancel-wrong",
                &PeriodCloseCancelInput {
                    expected_version: 9,
                    reason: "Wrong version".into(),
                },
                false,
            )
            .await,
            "VERSION_CONFLICT",
        );
        let cancelled = cancel(
            pool,
            &maker,
            "close-cancel-1",
            &PeriodCloseCancelInput {
                expected_version: 1,
                reason: "Correct the workpapers".into(),
            },
            false,
        )
        .await
        .unwrap();
        assert_eq!(cancelled.state, "open");
        assert_eq!(cancelled.version, 2);
    })
    .await;
}

#[tokio::test]
async fn period_close_requires_independent_approver_and_stale_evidence() {
    account::with_system(|system| async move {
        let p = setup(system).await;
        let pool = &p.system.holdings[0];
        seed(pool).await;
        let maker = actor("fixture-a", "finance-fixture-a");
        let reviewer = actor("fixture-b", "finance-fixture-b");
        let begun = begin(pool, &maker, "close-begin-3").await.unwrap();
        assert_eq!(begun.version, 1);
        assert_business(
            close(pool, &maker, "close-self", &proof(1), true).await,
            "CLOSE_APPROVAL_SEPARATION",
        );
        sqlx::query(
            "INSERT INTO finance_bank_statements(id,company_id,bank_account,statement_number,statement_date,opening_minor,closing_minor,closing_fx_rate_micros,base_closing_minor,source_hash,status,version,imported_by,created_at) \
             VALUES('close-statement-2','company','close-bank','ST-CLOSE-2','2026-01-31',0,250,1000000,250,'close-hash-2','imported',1,'fixture-a',1)",
        )
        .execute(pool.raw())
        .await
        .unwrap();
        assert_business(
            close(pool, &reviewer, "close-stale", &proof(1), true).await,
            "CLOSE_RECONCILIATION_STALE",
        );
        let cancelled = cancel(
            pool,
            &maker,
            "close-cancel-2",
            &PeriodCloseCancelInput {
                expected_version: 1,
                reason: "Reconcile the changed bank evidence".into(),
            },
            false,
        )
        .await
        .unwrap();
        assert_eq!(cancelled.state, "open");
    })
    .await;
}

#[tokio::test]
async fn period_close_replays_command_and_isolates_company() {
    account::with_system(|system| async move {
        let p = setup(system).await;
        let pool = &p.system.holdings[0];
        seed(pool).await;
        let maker = actor("fixture-a", "finance-fixture-a");
        let first = begin(pool, &maker, "close-replay-1").await.unwrap();
        let replay = begin(pool, &maker, "close-replay-1").await.unwrap();
        assert_eq!(first.reconciliation_hash, replay.reconciliation_hash);
        assert_eq!(first.version, replay.version);
        let checks: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM finance_close_checks WHERE company_id='company' AND period_id='period'",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(checks, 5);
        assert_business(
            cancel(
                pool,
                &maker,
                "close-replay-1",
                &PeriodCloseCancelInput {
                    expected_version: 1,
                    reason: "Reuse the begin command key".into(),
                },
                false,
            )
            .await,
            "IDEMPOTENCY_CONFLICT",
        );
        let other = actor_for("company-2");
        assert_business(begin(pool, &other, "close-other-company").await, "PERIOD_NOT_FOUND");
    })
    .await;
}

fn workpapers(sets: &[&str], version: i64) -> PeriodCloseProofInput {
    PeriodCloseProofInput {
        proof: "Reviewed close workpapers".into(),
        expected_version: Some(version),
        attachment_set_ids: sets.iter().map(|value| (*value).to_string()).collect(),
    }
}

#[tokio::test]
async fn period_close_binds_close_workpapers_and_replays_without_rebinding() {
    account::with_system(|system| async move {
        let p = setup(system).await;
        let pool = &p.system.holdings[0];
        seed(pool).await;
        let maker = actor("fixture-a", "finance-fixture-a");
        let reviewer = actor("fixture-b", "finance-fixture-b");
        begin(pool, &maker, "close-begin-workpapers").await.unwrap();

        let input = workpapers(&["close-set"], 1);
        let closed = close(pool, &reviewer, "close-workpapers-1", &input, true)
            .await
            .unwrap();
        assert_eq!(closed.state, "closed");
        assert_eq!(closed.version, 2);

        let set: (String, Option<String>, Option<i64>) = sqlx::query_as(
            "SELECT state,bound_command_id,bound_at FROM attachment_sets WHERE id='close-set'",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(set.0, "bound");
        assert_eq!(set.1.as_deref(), Some("close-workpapers-1"));
        assert_eq!(set.2, Some(NOW));
        let link: (String, Option<String>, Option<String>, Option<i64>) = sqlx::query_as(
            "SELECT state,binding_type,binding_id,bound_at FROM attachment_links WHERE id='close-link'",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(link.0, "bound");
        assert_eq!(link.1.as_deref(), Some("finance_period_close"));
        assert_eq!(link.2.as_deref(), Some("period:2"));
        assert_eq!(link.3, Some(NOW));
        let (events, details): (i64, String) = sqlx::query_as(
            "SELECT COUNT(*),COALESCE(MAX(details_json),'') FROM attachment_events WHERE action='set.bound' AND set_id='close-set'",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(events, 1);
        let details: Value = serde_json::from_str(&details).unwrap();
        assert_eq!(details["bindingType"], "finance_period_close");
        assert_eq!(details["bindingId"], "period:2");
        assert_eq!(details["targetId"], "period");
        assert_eq!(details["expectedTargetVersion"], 1);
        let (receipts, saved): (i64, String) = sqlx::query_as(
            "SELECT COUNT(*),COALESCE(MAX(result_json),'') FROM command_receipts WHERE command_id='close-workpapers-1'",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(receipts, 1);
        let saved: PeriodCloseResult = serde_json::from_str(&saved).unwrap();
        assert_eq!(saved.state, "closed");
        assert_eq!(saved.version, 2);
        assert_eq!(saved.reconciliation_hash, closed.reconciliation_hash);

        let replay = close(pool, &reviewer, "close-workpapers-1", &input, true)
            .await
            .unwrap();
        assert_eq!(replay.state, closed.state);
        assert_eq!(replay.version, closed.version);
        assert_eq!(replay.reconciliation_hash, closed.reconciliation_hash);
        let (receipts, events, version): (i64, i64, i64) = sqlx::query_as(
            "SELECT (SELECT COUNT(*) FROM command_receipts WHERE command_id='close-workpapers-1'),\
             (SELECT COUNT(*) FROM attachment_events WHERE action='set.bound' AND set_id='close-set'),\
             (SELECT close_version FROM finance_periods WHERE id='period')",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!((receipts, events, version), (1, 1, 2));

        // A changed body under the same key conflicts before any new binding.
        let changed = workpapers(&["close-set-version"], 1);
        assert_business(
            close(pool, &reviewer, "close-workpapers-1", &changed, true).await,
            "IDEMPOTENCY_CONFLICT",
        );
        let draft: (String, Option<String>) = sqlx::query_as(
            "SELECT state,bound_command_id FROM attachment_sets WHERE id='close-set-version'",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(draft, ("draft".into(), None));
    })
    .await;
}

#[tokio::test]
async fn period_close_rejects_invalid_workpapers_without_effects_and_rolls_back() {
    account::with_system(|system| async move {
        let p = setup(system).await;
        let pool = &p.system.holdings[0];
        seed(pool).await;
        let maker = actor("fixture-a", "finance-fixture-a");
        let reviewer = actor("fixture-b", "finance-fixture-b");
        begin(pool, &maker, "close-begin-reject-workpapers").await.unwrap();

        for (index, (set, code)) in [
            ("close-set-foreign", "ATTACHMENT_SET_NOT_FOUND"),
            ("close-set-target", "ATTACHMENT_SET_TARGET"),
            ("close-set-version", "ATTACHMENT_SET_STALE"),
            ("close-set-short", "ATTACHMENT_REQUIRED"),
        ]
        .into_iter()
        .enumerate()
        {
            assert_business(
                close(
                    pool,
                    &reviewer,
                    &format!("close-reject-{index}"),
                    &workpapers(&[set], 1),
                    true,
                )
                .await,
                code,
            );
            let state: (String, i64) = sqlx::query_as(
                "SELECT state,close_version FROM finance_periods WHERE id='period'",
            )
            .fetch_one(pool.raw())
            .await
            .unwrap();
            assert_eq!(state, ("closing".into(), 1));
            let effects: (i64, i64, i64) = sqlx::query_as(
                "SELECT (SELECT COUNT(*) FROM command_receipts WHERE command_id LIKE 'close-reject-%'),\
                 (SELECT COUNT(*) FROM attachment_events WHERE action='set.bound'),\
                 (SELECT COUNT(*) FROM attachment_sets WHERE state='bound')",
            )
            .fetch_one(pool.raw())
            .await
            .unwrap();
            assert_eq!(effects, (0, 0, 0));
        }
        let bound_links: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM attachment_links WHERE state<>'draft'",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(bound_links, 0);

        // A close that reaches every effect rolls back the period, set, link,
        // event and receipt together.
        {
            let mut tx = pool.raw().begin().await.unwrap();
            let mut evidence = CloseWorkpapers::new(&reviewer);
            let command = CommandKey::new("close-workpapers-rollback").unwrap();
            let input = workpapers(&["close-set"], 1);
            let closed = close_period_with_evidence(ClosePeriodWithEvidenceParams {
                c: &mut tx,
                actor: &reviewer,
                command: &command,
                period_id: "period",
                input: &input,
                can_approve: true,
                now: NOW,
                evidence: &mut evidence,
            })
            .await
            .unwrap();
            assert_eq!(closed.version, 2);
            tx.rollback().await.unwrap();
        }
        let state: (String, i64) = sqlx::query_as(
            "SELECT state,close_version FROM finance_periods WHERE id='period'",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(state, ("closing".into(), 1));
        let effects: (i64, i64, i64, i64) = sqlx::query_as(
            "SELECT (SELECT COUNT(*) FROM command_receipts WHERE command_id='close-workpapers-rollback'),\
             (SELECT COUNT(*) FROM attachment_events WHERE action='set.bound'),\
             (SELECT COUNT(*) FROM attachment_sets WHERE state='bound'),\
             (SELECT COUNT(*) FROM attachment_links WHERE state='bound')",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(effects, (0, 0, 0, 0));

        let closed = close(
            pool,
            &reviewer,
            "close-workpapers-final",
            &workpapers(&["close-set"], 1),
            true,
        )
        .await
        .unwrap();
        assert_eq!(closed.state, "closed");
        assert_eq!(closed.version, 2);
    })
    .await;
}

#[tokio::test]
async fn period_close_proof_length_matches_the_typescript_schema() {
    account::with_system(|system| async move {
        let p = setup(system).await;
        let pool = &p.system.holdings[0];
        seed(pool).await;
        let maker = actor("fixture-a", "finance-fixture-a");
        let reviewer = actor("fixture-b", "finance-fixture-b");
        begin(pool, &maker, "close-begin-proof-parity")
            .await
            .unwrap();
        // closeProofSchema trims and accepts one character; the native adapter
        // must not require a longer proof than the installed TypeScript route.
        let mut short = proof(1);
        short.proof = "a".into();
        let closed = close(pool, &reviewer, "close-proof-parity", &short, true)
            .await
            .unwrap();
        assert_eq!(closed.state, "closed");
        let blank = PeriodCloseProofInput {
            proof: "   ".into(),
            expected_version: Some(2),
            attachment_set_ids: Vec::new(),
        };
        assert_business(
            close(pool, &reviewer, "close-blank-proof", &blank, true).await,
            "INVALID_CLOSE_PROOF",
        );
    })
    .await;
}

#[tokio::test]
async fn period_close_blocks_legacy_invoice_on_foreign_control_account() {
    account::with_system(|system| async move {
        let p = setup(system).await;
        let pool = &p.system.holdings[0];
        seed(pool).await;
        sqlx::raw_sql(
            "INSERT INTO finance_charts(id,company_id,name,base_currency,status,created_by,created_at,updated_at)VALUES('chart-2','company-2','Foreign','THB','active','fixture-a',0,0);\
             INSERT INTO finance_accounts(id,company_id,chart_id,code,name,category,currency,is_control,control_kind,status,version,created_at,updated_at)VALUES('close-ar-foreign','company-2','chart-2','1100','Foreign receivables','asset','THB',1,'receivable','active',1,0,0);\
             INSERT INTO finance_parties(id,company_id,kind,code,name,currency,status,version,created_at,updated_at)VALUES('close-party','company','customer','CLOSE-CUS','Close customer','THB','active',1,0,0);\
             INSERT INTO finance_invoices(id,company_id,party_id,kind,invoice_number,invoice_date,due_date,currency,subtotal_minor,tax_minor,total_minor,outstanding_minor,debit_account_id,credit_account_id,status,version,created_by,created_at,updated_at)VALUES('close-foreign-invoice','company','close-party','receivable','INV-CLOSE-FOREIGN','2026-01-15','2026-02-14','THB',10000,0,10000,0,'close-ar-foreign','sales','paid',1,'fixture-a',0,0);",
        )
        .execute(pool.raw())
        .await
        .unwrap();
        let maker = actor("fixture-a", "finance-fixture-a");
        let read = workspace(pool, &maker).await.unwrap();
        assert!(!read.reconciliation_ready);
        assert!(read.blockers > 0);
        assert_business(
            begin(pool, &maker, "close-begin-foreign-invoice").await,
            "CLOSE_RECONCILIATION_FAILED",
        );
        let state: String =
            sqlx::query_scalar("SELECT state FROM finance_periods WHERE id='period'")
                .fetch_one(pool.raw())
                .await
                .unwrap();
        assert_eq!(state, "open");
    })
    .await;
}

#[tokio::test]
async fn period_close_blocks_return_vat_on_foreign_tax_account() {
    account::with_system(|system| async move {
        let p = setup(system).await;
        let pool = &p.system.holdings[0];
        seed(pool).await;
        sqlx::raw_sql(
            "INSERT INTO finance_charts(id,company_id,name,base_currency,status,created_by,created_at,updated_at)VALUES('chart-2','company-2','Foreign','THB','active','fixture-a',0,0);\
             INSERT INTO finance_accounts(id,company_id,chart_id,code,name,category,currency,is_control,control_kind,status,version,created_at,updated_at)VALUES('close-vat-wrong-account','company-2','chart-2','2200','Foreign output tax','liability','THB',0,'none','active',1,0,0);\
             INSERT INTO finance_parties(id,company_id,kind,code,name,currency,status,version,created_at,updated_at)VALUES('close-party','company','customer','CLOSE-CUS','Close customer','THB','active',1,0,0);\
             INSERT INTO finance_accounting_profiles(id,company_id,statutory_chart_id,standard,fiscal_start_month,effective_date,eligibility_evidence,policy_evidence,tax_basis,inventory_policy,depreciation_policy,status,version,prepared_by,reviewed_by,created_at,reviewed_at)VALUES('close-profile','company','chart','TFRS for NPAEs',1,'2026-01-01','eligible','policy','current_tax','moving_average','straight_line','approved',1,'fixture-a','fixture-b',0,1);\
             INSERT INTO finance_journals(id,company_id,chart_id,period_id,journal_number,entry_date,currency,status,created_by,posted_by,posted_at,created_at,updated_at)VALUES('close-vat-book-journal','company','book-chart','period','J-CLOSE-VAT-BOOK','2026-01-10','THB','posted','fixture-a','fixture-a',0,0,0),('close-vat-credit-journal','company','chart','period','J-CLOSE-VAT-CREDIT','2026-01-20','THB','posted','fixture-a','fixture-a',0,0,0);\
             INSERT INTO finance_journal_lines(id,journal_id,account_id,debit_minor,credit_minor,base_debit_minor,base_credit_minor,dimension_json,ordinal)VALUES('close-vat-book-line-1','close-vat-book-journal','book-cash',10700,0,10700,0,'{}',0),('close-vat-book-line-2','close-vat-book-journal','book-sales',0,10700,0,10700,'{}',1),('close-vat-credit-line-1','close-vat-credit-journal','sales',10700,0,10700,0,'{}',0),('close-vat-credit-line-2','close-vat-credit-journal','cash',0,10700,0,10700,'{}',1);\
             INSERT INTO finance_invoices(id,company_id,party_id,kind,invoice_number,invoice_date,due_date,currency,subtotal_minor,tax_minor,total_minor,outstanding_minor,debit_account_id,credit_account_id,tax_account_id,status,journal_id,version,created_by,created_at,updated_at)VALUES('close-vat-invoice','company','close-party','receivable','INV-CLOSE-VAT','2026-01-10','2026-02-09','THB',10000,700,10700,10700,'book-cash','book-sales','close-vat-wrong-account','posted','close-vat-book-journal',1,'fixture-a',0,0);",
        )
        .execute(pool.raw())
        .await
        .unwrap();
        sqlx::raw_sql(
            "INSERT INTO commerce_orders(id,company_id,branch_id,kind,number,party_id,currency,order_date,due_date,state,subtotal_minor,tax_minor,version,created_by,created_at,updated_at)VALUES('close-vat-order','company','company','sales','SO-CLOSE-VAT','close-party','THB','2026-01-10','2026-01-20','confirmed',10000,700,1,'fixture-a',0,0);\
             INSERT INTO commerce_fulfillments(id,order_id,number,fulfillment_date,created_by,created_at,invoice_id,version)VALUES('close-vat-fulfillment','close-vat-order','F-CLOSE-VAT','2026-01-10','fixture-a',0,'close-vat-invoice',1);\
             INSERT INTO commerce_returns(id,company_id,branch_id,order_id,fulfillment_id,invoice_id,kind,number,return_date,reason,status,subtotal_minor,tax_minor,total_minor,credit_journal_id,version,requested_by,approved_by,created_at,updated_at)VALUES('close-vat-return','company','company','close-vat-order','close-vat-fulfillment','close-vat-invoice','customer_return','RET-CLOSE-VAT','2026-01-20','Customer return','posted',10000,700,10700,'close-vat-credit-journal',1,'fixture-a','fixture-b',0,0);\
             INSERT INTO finance_tax_entries(id,company_id,chart_id,financial_event_id,tax_account_id,source_type,source_id,source_version,direction,document_date,accounting_date,tax_point_date,claim_month,document_reference,treatment,deductible_bps,taxable_minor,tax_minor,deductible_minor,source_hash,evidence_json,status,version,prepared_by,reviewed_by,created_at,reviewed_at)VALUES('close-vat-entry','company','chart','journal-event-close-vat-credit-journal','close-vat-wrong-account','commerce_return','close-vat-return',1,'output','2026-01-20','2026-01-20','2026-01-20','2026-01','RET-CLOSE-VAT','standard',10000,10000,700,700,'close-vat-hash','{}','approved',1,'fixture-a','fixture-b',0,1);",
        )
        .execute(pool.raw())
        .await
        .unwrap();
        let maker = actor("fixture-a", "finance-fixture-a");
        let read = workspace(pool, &maker).await.unwrap();
        let vat = read.vat.expect("approved statutory profile");
        assert_eq!(vat.missing, 0);
        assert!(!vat.ready);
        assert!(!read.reconciliation_ready);
        assert_business(
            begin(pool, &maker, "close-begin-return-vat").await,
            "CLOSE_VAT_RECONCILIATION_FAILED",
        );
        let state: String =
            sqlx::query_scalar("SELECT state FROM finance_periods WHERE id='period'")
                .fetch_one(pool.raw())
                .await
                .unwrap();
        assert_eq!(state, "open");
    })
    .await;
}

#[tokio::test]
async fn period_close_reads_control_account_name_with_pipe() {
    account::with_system(|system| async move {
        let p = setup(system).await;
        let pool = &p.system.holdings[0];
        seed(pool).await;
        sqlx::query("UPDATE finance_accounts SET name='Bank | Operating' WHERE id='close-bank'")
            .execute(pool.raw())
            .await
            .unwrap();
        let maker = actor("fixture-a", "finance-fixture-a");
        let read = workspace(pool, &maker).await.unwrap();
        assert!(read.reconciliation_ready);
        let bank = read
            .reconciliations
            .iter()
            .find(|row| row.account_id == "close-bank")
            .expect("bank control row");
        assert_eq!(bank.account_name, "Bank | Operating");
        let begun = begin(pool, &maker, "close-begin-pipe-name").await.unwrap();
        assert_eq!(begun.state, "closing");
        assert_eq!(begun.version, 1);
    })
    .await;
}
