#![allow(dead_code)]
#[path = "../../support/finance/review-composition.rs"]
mod review;

use erpx_finance_server::public::finance_tax_identity_command::{
    DecideTaxIdentity, TaxIdentityCommandActor, TaxIdentityCommandFacts,
    TaxIdentityDecisionInput, TaxIdentityDecisionResult, TaxSignatureMetadata,
    TaxSignaturePort, decide_tax_identity, lock_finance_tax_identity_command_sources,
};
use erpx_platform_runtime_server::public::postgres::{DatabasePool, PgTransactionError};
use erpx_platform_shared_server::public::{BusinessError, Clock as _, CommandKey, FailureKind};
use serde_json::json;
use sqlx::{Connection as _, PgConnection, Row as _};
use std::future::Future;
use std::pin::Pin;
use std::sync::Mutex;

const PARTY: &str = "taxid-party";
const NULL_ID: &str = "taxid-null-approve";
const NULL_SECOND: &str = "taxid-null-second";
const PARTY_ID: &str = "taxid-party-approve";
const PARTY_SECOND: &str = "taxid-party-second";
const PARTY2: &str = "taxid-party2";
const LINKED: &str = "taxid-party-linked-approve";
const LINK: &str = "taxid-signer-link";
const SHA: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
const NULL_KEY: &str = "taxid-null-approve-key";
const PARTY_KEY: &str = "taxid-party-approve-key";
const NULL_SECOND_KEY: &str = "taxid-null-second-key";
const PARTY_SECOND_KEY: &str = "taxid-party-second-key";
const LINKED_DENY_KEY: &str = "taxid-party-linked-deny-key";
const LINKED_KEY: &str = "taxid-party-linked-key";
const REASON: &str = "Independent synthetic approval review.";
const OP: &str = "finance.taxIdentity.decide";

fn lease() {
    assert!(
        std::env::var("ERPX_TEST_ADMIN_URL").is_ok_and(|url| !url.trim().is_empty()),
        "leased PostgreSQL required: ERPX_TEST_ADMIN_URL must be set"
    );
}

fn actor() -> TaxIdentityCommandActor {
    TaxIdentityCommandActor {
        user_id: "fixture-b".to_owned(),
        assignment_id: "finance-fixture-b".to_owned(),
        role: "custom_finance_review".to_owned(),
        authority: None,
        iam: None,
        company_id: "company".to_owned(),
        branch_id: None,
        department_id: None,
    }
}

fn linked_actor() -> TaxIdentityCommandActor {
    TaxIdentityCommandActor {
        user_id: "fixture-c".to_owned(),
        assignment_id: "finance-fixture-c".to_owned(),
        role: "custom_finance_review".to_owned(),
        authority: None,
        iam: Some(json!({"personUserIds": ["fixture-a"]})),
        company_id: "company".to_owned(),
        branch_id: None,
        department_id: None,
    }
}

fn facts() -> TaxIdentityCommandFacts {
    TaxIdentityCommandFacts {
        has_write_permission: true,
        has_approve_permission: true,
        purchased: true,
        enforcement_disabled: false,
    }
}

struct FakeSig {
    calls: Mutex<Vec<String>>,
}

impl FakeSig {
    fn new() -> Self {
        Self {
            calls: Mutex::new(Vec::new()),
        }
    }

    fn calls(&self) -> Vec<String> {
        self.calls.lock().unwrap().clone()
    }

    fn record(&self, call: String) {
        self.calls.lock().unwrap().push(call);
    }
}

impl TaxSignaturePort for FakeSig {
    fn metadata<'a>(
        &'a self,
        _connection: &'a mut PgConnection,
        company_id: &'a str,
        identity_id: &'a str,
        link_id: &'a str,
    ) -> Pin<Box<dyn Future<Output = Result<Option<TaxSignatureMetadata>, PgTransactionError<BusinessError>>> + Send + 'a>>
    {
        Box::pin(async move {
            self.record(format!(
                "metadata:{company_id}:{identity_id}:{link_id}"
            ));
            Ok(Some(TaxSignatureMetadata {
                checksum_sha256: SHA.to_owned(),
                media_type: "image/png".to_owned(),
                bytes: 150_000,
            }))
        })
    }

    fn content<'a>(
        &'a self,
        _connection: &'a mut PgConnection,
        _actor: &'a TaxIdentityCommandActor,
        link_id: &'a str,
    ) -> Pin<Box<dyn Future<Output = Result<(String, String), PgTransactionError<BusinessError>>> + Send + 'a>>
    {
        Box::pin(async move {
            self.record(format!("content:{link_id}"));
            Ok((SHA.to_owned(), "c3ludGhldGljLXNpZ25hdHVyZQ==".to_owned()))
        })
    }

    fn guard_ok<'a>(
        &'a self,
        _connection: &'a mut PgConnection,
        _actor: &'a TaxIdentityCommandActor,
        link_id: &'a str,
        identity_id: &'a str,
        sha256: &'a str,
    ) -> Pin<Box<dyn Future<Output = Result<bool, PgTransactionError<BusinessError>>> + Send + 'a>>
    {
        Box::pin(async move {
            self.record(format!("guard:{link_id}:{identity_id}:{sha256}"));
            Ok(true)
        })
    }
}

async fn seed(pool: &DatabasePool) {
    sqlx::raw_sql(
        "INSERT INTO finance_parties(id,company_id,kind,code,name,currency,status,version,created_at,updated_at)VALUES\
         ('taxid-party','company','supplier','SUP-TAXID','Synthetic tax identity supplier','THB','active',1,0,0),\
         ('taxid-party2','company','supplier','SUP-TAXID2','Synthetic second tax identity supplier','THB','active',1,0,0) ON CONFLICT DO NOTHING;\
         INSERT INTO attachment_sets(id,company_id,target_type,target_id,component_kind,purpose_key,expected_target_version,policy_version,classification,audience_json,state,created_by,created_at,updated_at)VALUES\
         ('taxid-signer-set','company','finance_tax_identity','taxid-null-approve','record','signer_signature',1,1,'restricted','[]','draft','fixture-a',0,0) ON CONFLICT DO NOTHING;\
         INSERT INTO attachment_links(id,set_id,caption,state,created_by,created_at,expires_at)VALUES\
         ('taxid-signer-link','taxid-signer-set','Synthetic signer signature.','draft','fixture-a',0,9000000000000) ON CONFLICT DO NOTHING;\
         INSERT INTO upload_intents(id,owner_type,owner_id,purpose,original_name,media_type,declared_bytes,actual_bytes,checksum_sha256,staging_key,final_key,revision,status,created_by,expires_at,created_at,updated_at,owner_version,attachment_set_id,attachment_link_id,company_id,quarantine_key)VALUES\
         ('taxid-signer-upload','finance_tax_identity','taxid-null-approve','signer_signature','synthetic-signer.png','image/png',150000,150000,'0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef','synthetic/taxid/signer-1-staging.png','synthetic/taxid/signer-1.png',1,'ready','fixture-a',9000000000000,0,0,1,'taxid-signer-set','taxid-signer-link','company','synthetic/taxid/signer-1-staging.png') ON CONFLICT DO NOTHING;\
         INSERT INTO attachments(id,upload_id,owner_type,owner_id,purpose,object_key,revision,original_name,media_type,bytes,checksum_sha256,created_by,created_at,company_id)VALUES\
         ('taxid-signer-source','taxid-signer-upload','finance_tax_identity','taxid-null-approve','signer_signature','synthetic/taxid/signer-1.png',1,'synthetic-signer.png','image/png',150000,'0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef','fixture-a',0,'company') ON CONFLICT DO NOTHING;\
         UPDATE attachment_links SET attachment_id='taxid-signer-source',upload_intent_id='taxid-signer-upload' WHERE id='taxid-signer-link';\
         INSERT INTO finance_tax_identities(id,company_id,party_id,legal_name,tax_id,address,branch_code,entity_kind,vat_registered,vat_registration_evidence,effective_from,effective_to,previous_identity_id,signer_name,signer_authority,signature_link_id,signature_sha256,signature_media_type,signature_data_uri,rule_pack_version,evidence_ref,status,created_by,reviewed_by,review_reason,reviewed_at,version,created_at,updated_at)VALUES\
         ('taxid-null-approve','company',NULL,'Synthetic Payer Company Limited','0999999999991','99 Synthetic Road, Bangkok 10000','00000','domestic_company',true,'Synthetic reviewed VAT registration for engineering assertions.','2026-01-01','2026-12-31',NULL,'Synthetic Signer','Synthetic authorized payer signature evidence.',NULL,NULL,NULL,NULL,'TH-WHT-2026-10-03-r1','Synthetic tax identity; no real taxpayer data.','draft','fixture-a',NULL,NULL,NULL,1,0,0),\
         ('taxid-null-second','company',NULL,'Synthetic Payer Company Limited','0999999999991','99 Synthetic Road, Bangkok 10000','00000','domestic_company',true,'Synthetic reviewed VAT registration for engineering assertions.','2026-01-01','2026-12-31',NULL,'Synthetic Signer','Synthetic authorized payer signature evidence.',NULL,NULL,NULL,NULL,'TH-WHT-2026-10-03-r1','Synthetic tax identity; no real taxpayer data.','draft','fixture-a',NULL,NULL,NULL,1,0,0),\
         ('taxid-party-approve','company','taxid-party','Synthetic Supplier Company Limited','0888888888881','98 Synthetic Road, Bangkok 10000','00000','domestic_company',true,'Synthetic reviewed VAT registration for engineering assertions.','2026-01-01','2026-12-31',NULL,NULL,NULL,NULL,NULL,NULL,NULL,'TH-WHT-2026-10-03-r1','Synthetic tax identity; no real taxpayer data.','draft','fixture-a',NULL,NULL,NULL,1,0,0),\
         ('taxid-party-second','company','taxid-party','Synthetic Supplier Company Limited','0888888888881','98 Synthetic Road, Bangkok 10000','00000','domestic_company',true,'Synthetic reviewed VAT registration for engineering assertions.','2026-01-01','2026-12-31',NULL,NULL,NULL,NULL,NULL,NULL,NULL,'TH-WHT-2026-10-03-r1','Synthetic tax identity; no real taxpayer data.','draft','fixture-a',NULL,NULL,NULL,1,0,0),\
         ('taxid-party-linked-approve','company','taxid-party2','Synthetic Linked Supplier Company Limited','0777777777771','97 Synthetic Road, Bangkok 10000','00000','domestic_company',true,'Synthetic reviewed VAT registration for engineering assertions.','2026-01-01','2026-12-31',NULL,NULL,NULL,NULL,NULL,NULL,NULL,'TH-WHT-2026-10-03-r1','Synthetic tax identity; no real taxpayer data.','draft','fixture-a',NULL,NULL,NULL,1,0,0) ON CONFLICT DO NOTHING;",
    )
    .execute(pool.raw())
    .await
    .unwrap();
}

type ApproveOutcome = Result<TaxIdentityDecisionResult, PgTransactionError<BusinessError>>;

async fn approve(
    p: &review::Prepared,
    sig: &FakeSig,
    key: &str,
    identity_id: &str,
    link: Option<&str>,
) -> ApproveOutcome {
    approve_as(p, sig, &actor(), key, identity_id, link).await
}

async fn approve_as(
    p: &review::Prepared,
    sig: &FakeSig,
    actor: &TaxIdentityCommandActor,
    key: &str,
    identity_id: &str,
    link: Option<&str>,
) -> ApproveOutcome {
    let command_facts = facts();
    let input = TaxIdentityDecisionInput {
        expected_version: 1,
        action: "approve".to_owned(),
        reason: REASON.to_owned(),
        signature_link_id: link.map(ToOwned::to_owned),
    };
    let mut connection = p.pool.raw().acquire().await.unwrap();
    let mut tx = connection
        .begin_with("BEGIN ISOLATION LEVEL SERIALIZABLE")
        .await
        .unwrap();
    lock_finance_tax_identity_command_sources(&mut *tx)
        .await
        .unwrap();
    let result = decide_tax_identity(
        &mut *tx,
        DecideTaxIdentity {
            actor,
            facts: &command_facts,
            signature: Some(sig),
            command: &CommandKey::new(key).unwrap(),
            identity_id,
            input: &input,
            now: p.system.scenario.clock.now().get(),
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

async fn check_receipt(p: &review::Prepared, key: &str, record_id: &str) {
    let pool = p.pool.raw();
    let receipt: (String, String, String) = sqlx::query_as(
        "SELECT operation,actor_id,record_id FROM command_receipts WHERE command_id=$1",
    )
    .bind(key)
    .fetch_one(pool)
    .await
    .unwrap();
    assert_eq!(
        receipt,
        (OP.to_owned(), "fixture-b".to_owned(), record_id.to_owned())
    );
    let audit: (String, String, String, String) = sqlx::query_as(
        "SELECT actor_id,assignment_id,action,record_id FROM audit_events WHERE command_id=$1",
    )
    .bind(key)
    .fetch_one(pool)
    .await
    .unwrap();
    assert_eq!(
        audit,
        (
            "fixture-b".to_owned(),
            "finance-fixture-b".to_owned(),
            OP.to_owned(),
            record_id.to_owned()
        )
    );
    let outbox: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM outbox_events WHERE command_id=$1 AND event_type=$2",
    )
    .bind(key)
    .bind(OP)
    .fetch_one(pool)
    .await
    .unwrap();
    assert_eq!(outbox, 1);
}

fn independent(result: &ApproveOutcome) {
    match result {
        Err(PgTransactionError::Business(error)) => {
            assert_eq!(error.kind, FailureKind::Forbidden);
            assert_eq!(error.code, "INDEPENDENT_APPROVER_REQUIRED");
        }
        other => panic!("expected INDEPENDENT_APPROVER_REQUIRED, got {other:?}"),
    }
}

fn unavailable(result: &ApproveOutcome) {
    match result {
        Err(PgTransactionError::Business(error)) => {
            assert_eq!(error.kind, FailureKind::Unavailable);
            assert_eq!(error.code, "FINANCE_TAX_IDENTITY_COMMAND_UNAVAILABLE");
        }
        other => panic!("expected FINANCE_TAX_IDENTITY_COMMAND_UNAVAILABLE, got {other:?}"),
    }
}

#[tokio::test]
async fn tax_identity_approve_null_and_party_attribution_and_typed_null_guard() {
    lease();
    review::account::with_system(|system| async move {
        let p = review::setup(system).await;
        seed(&p.pool).await;
        let now = p.system.scenario.clock.now().get();

        let sig = FakeSig::new();
        let approved_null = approve(&p, &sig, NULL_KEY, NULL_ID, Some(LINK))
            .await
            .unwrap();
        assert_eq!(approved_null.id, NULL_ID);
        assert_eq!(approved_null.status, "approved");
        assert_eq!(approved_null.version, 2);
        assert_eq!(approved_null.signature_sha256.as_deref(), Some(SHA));
        assert_eq!(
            sig.calls(),
            vec![
                format!("metadata:company:{NULL_ID}:{LINK}"),
                format!("content:{LINK}"),
                format!("guard:{LINK}:{NULL_ID}:{SHA}"),
            ]
        );
        let null_row = sqlx::query(
            "SELECT party_id,status,created_by,reviewed_by,review_reason,reviewed_at,version,\
             signature_link_id,signature_sha256,signature_media_type,signature_data_uri \
             FROM finance_tax_identities WHERE id=$1",
        )
        .bind(NULL_ID)
        .fetch_one(p.pool.raw())
        .await
        .unwrap();
        assert_eq!(
            null_row.try_get::<Option<String>, _>("party_id").unwrap(),
            None
        );
        assert_eq!(null_row.try_get::<String, _>("status").unwrap(), "approved");
        assert_eq!(
            null_row.try_get::<String, _>("created_by").unwrap(),
            "fixture-a"
        );
        assert_eq!(
            null_row.try_get::<String, _>("reviewed_by").unwrap(),
            "fixture-b"
        );
        assert_eq!(
            null_row.try_get::<String, _>("review_reason").unwrap(),
            REASON
        );
        assert_eq!(null_row.try_get::<i64, _>("reviewed_at").unwrap(), now);
        assert_eq!(null_row.try_get::<i64, _>("version").unwrap(), 2);
        assert_eq!(
            null_row.try_get::<String, _>("signature_link_id").unwrap(),
            LINK
        );
        assert_eq!(
            null_row.try_get::<String, _>("signature_sha256").unwrap(),
            SHA
        );
        assert_eq!(
            null_row
                .try_get::<String, _>("signature_media_type")
                .unwrap(),
            "image/png"
        );
        assert_eq!(
            null_row
                .try_get::<String, _>("signature_data_uri")
                .unwrap(),
            "data:image/png;base64,c3ludGhldGljLXNpZ25hdHVyZQ=="
        );
        check_receipt(&p, NULL_KEY, NULL_ID).await;

        let replayed_null = approve(&p, &sig, NULL_KEY, NULL_ID, Some(LINK))
            .await
            .unwrap();
        assert_eq!(replayed_null, approved_null);
        assert_eq!(sig.calls().len(), 3);
        assert_eq!(
            count(
                &p,
                "SELECT count(*) FROM command_receipts WHERE command_id=$1",
                NULL_KEY
            )
            .await,
            1
        );

        let approved_party = approve(&p, &sig, PARTY_KEY, PARTY_ID, None)
            .await
            .unwrap();
        assert_eq!(approved_party.id, PARTY_ID);
        assert_eq!(approved_party.status, "approved");
        assert_eq!(approved_party.version, 2);
        assert_eq!(approved_party.signature_sha256, None);
        assert_eq!(
            sig.calls(),
            vec![
                format!("metadata:company:{NULL_ID}:{LINK}"),
                format!("content:{LINK}"),
                format!("guard:{LINK}:{NULL_ID}:{SHA}"),
            ]
        );
        let party_row = sqlx::query(
            "SELECT party_id,status,created_by,reviewed_by,review_reason,reviewed_at,version,\
             signature_link_id,signature_sha256,signature_media_type,signature_data_uri \
             FROM finance_tax_identities WHERE id=$1",
        )
        .bind(PARTY_ID)
        .fetch_one(p.pool.raw())
        .await
        .unwrap();
        assert_eq!(
            party_row.try_get::<String, _>("party_id").unwrap(),
            PARTY
        );
        assert_eq!(party_row.try_get::<String, _>("status").unwrap(), "approved");
        assert_eq!(
            party_row.try_get::<String, _>("created_by").unwrap(),
            "fixture-a"
        );
        assert_eq!(
            party_row.try_get::<String, _>("reviewed_by").unwrap(),
            "fixture-b"
        );
        assert_eq!(
            party_row.try_get::<String, _>("review_reason").unwrap(),
            REASON
        );
        assert_eq!(party_row.try_get::<i64, _>("reviewed_at").unwrap(), now);
        assert_eq!(party_row.try_get::<i64, _>("version").unwrap(), 2);
        assert_eq!(
            party_row
                .try_get::<Option<String>, _>("signature_link_id")
                .unwrap(),
            None
        );
        assert_eq!(
            party_row
                .try_get::<Option<String>, _>("signature_sha256")
                .unwrap(),
            None
        );
        assert_eq!(
            party_row
                .try_get::<Option<String>, _>("signature_media_type")
                .unwrap(),
            None
        );
        assert_eq!(
            party_row
                .try_get::<Option<String>, _>("signature_data_uri")
                .unwrap(),
            None
        );
        check_receipt(&p, PARTY_KEY, PARTY_ID).await;

        let sig_null_second = FakeSig::new();
        let denied_null =
            approve(&p, &sig_null_second, NULL_SECOND_KEY, NULL_SECOND, Some(LINK)).await;
        unavailable(&denied_null);
        assert_eq!(
            sig_null_second.calls(),
            vec![
                format!("metadata:company:{NULL_SECOND}:{LINK}"),
                format!("content:{LINK}"),
                format!("guard:{LINK}:{NULL_SECOND}:{SHA}"),
            ]
        );
        let null_second_row = sqlx::query(
            "SELECT party_id,status,reviewed_by,version FROM finance_tax_identities WHERE id=$1",
        )
        .bind(NULL_SECOND)
        .fetch_one(p.pool.raw())
        .await
        .unwrap();
        assert_eq!(
            null_second_row
                .try_get::<Option<String>, _>("party_id")
                .unwrap(),
            None
        );
        assert_eq!(
            null_second_row.try_get::<String, _>("status").unwrap(),
            "draft"
        );
        assert_eq!(
            null_second_row
                .try_get::<Option<String>, _>("reviewed_by")
                .unwrap(),
            None
        );
        assert_eq!(null_second_row.try_get::<i64, _>("version").unwrap(), 1);
        assert_eq!(
            count(
                &p,
                "SELECT count(*) FROM command_receipts WHERE command_id=$1",
                NULL_SECOND_KEY
            )
            .await,
            0
        );
        assert_eq!(
            count(
                &p,
                "SELECT count(*) FROM outbox_events WHERE command_id=$1",
                NULL_SECOND_KEY
            )
            .await,
            0
        );

        let sig_party_second = FakeSig::new();
        let denied_party =
            approve(&p, &sig_party_second, PARTY_SECOND_KEY, PARTY_SECOND, None).await;
        unavailable(&denied_party);
        assert_eq!(sig_party_second.calls(), Vec::<String>::new());
        let party_second_row = sqlx::query(
            "SELECT party_id,status,reviewed_by,version FROM finance_tax_identities WHERE id=$1",
        )
        .bind(PARTY_SECOND)
        .fetch_one(p.pool.raw())
        .await
        .unwrap();
        assert_eq!(
            party_second_row.try_get::<String, _>("party_id").unwrap(),
            PARTY
        );
        assert_eq!(
            party_second_row.try_get::<String, _>("status").unwrap(),
            "draft"
        );
        assert_eq!(
            party_second_row
                .try_get::<Option<String>, _>("reviewed_by")
                .unwrap(),
            None
        );
        assert_eq!(party_second_row.try_get::<i64, _>("version").unwrap(), 1);
        assert_eq!(
            count(
                &p,
                "SELECT count(*) FROM command_receipts WHERE command_id=$1",
                PARTY_SECOND_KEY
            )
            .await,
            0
        );
        assert_eq!(
            count(
                &p,
                "SELECT count(*) FROM outbox_events WHERE command_id=$1",
                PARTY_SECOND_KEY
            )
            .await,
            0
        );
        let sig_linked_deny = FakeSig::new();
        let denied_linked = approve_as(
            &p,
            &sig_linked_deny,
            &linked_actor(),
            LINKED_DENY_KEY,
            LINKED,
            None,
        )
        .await;
        independent(&denied_linked);
        assert_eq!(sig_linked_deny.calls(), Vec::<String>::new());
        let linked_row = sqlx::query(
            "SELECT party_id,status,created_by,reviewed_by,review_reason,reviewed_at,version FROM finance_tax_identities WHERE id=$1",
        )
        .bind(LINKED)
        .fetch_one(p.pool.raw())
        .await
        .unwrap();
        assert_eq!(linked_row.try_get::<String, _>("party_id").unwrap(), PARTY2);
        assert_eq!(linked_row.try_get::<String, _>("status").unwrap(), "draft");
        assert_eq!(
            linked_row.try_get::<String, _>("created_by").unwrap(),
            "fixture-a"
        );
        assert_eq!(
            linked_row
                .try_get::<Option<String>, _>("reviewed_by")
                .unwrap(),
            None
        );
        assert_eq!(
            linked_row
                .try_get::<Option<String>, _>("review_reason")
                .unwrap(),
            None
        );
        assert_eq!(
            linked_row.try_get::<Option<i64>, _>("reviewed_at").unwrap(),
            None
        );
        assert_eq!(linked_row.try_get::<i64, _>("version").unwrap(), 1);
        assert_eq!(
            count(
                &p,
                "SELECT count(*) FROM command_receipts WHERE command_id=$1",
                LINKED_DENY_KEY
            )
            .await,
            0
        );
        assert_eq!(
            count(
                &p,
                "SELECT count(*) FROM audit_events WHERE command_id=$1",
                LINKED_DENY_KEY
            )
            .await,
            0
        );
        assert_eq!(
            count(
                &p,
                "SELECT count(*) FROM outbox_events WHERE command_id=$1",
                LINKED_DENY_KEY
            )
            .await,
            0
        );

        let sig_linked = FakeSig::new();
        let approved_linked = approve(&p, &sig_linked, LINKED_KEY, LINKED, None)
            .await
            .unwrap();
        assert_eq!(approved_linked.id, LINKED);
        assert_eq!(approved_linked.status, "approved");
        assert_eq!(approved_linked.version, 2);
        assert_eq!(approved_linked.signature_sha256, None);
        assert_eq!(sig_linked.calls(), Vec::<String>::new());
        let linked_done = sqlx::query(
            "SELECT party_id,status,created_by,reviewed_by,review_reason,reviewed_at,version FROM finance_tax_identities WHERE id=$1",
        )
        .bind(LINKED)
        .fetch_one(p.pool.raw())
        .await
        .unwrap();
        assert_eq!(
            linked_done.try_get::<String, _>("party_id").unwrap(),
            PARTY2
        );
        assert_eq!(linked_done.try_get::<String, _>("status").unwrap(), "approved");
        assert_eq!(
            linked_done.try_get::<String, _>("created_by").unwrap(),
            "fixture-a"
        );
        assert_eq!(
            linked_done.try_get::<String, _>("reviewed_by").unwrap(),
            "fixture-b"
        );
        assert_eq!(
            linked_done.try_get::<String, _>("review_reason").unwrap(),
            REASON
        );
        assert_eq!(linked_done.try_get::<i64, _>("reviewed_at").unwrap(), now);
        assert_eq!(linked_done.try_get::<i64, _>("version").unwrap(), 2);
        check_receipt(&p, LINKED_KEY, LINKED).await;
        assert_eq!(
            count(
                &p,
                "SELECT count(*) FROM command_receipts WHERE command_id=$1",
                LINKED_DENY_KEY
            )
            .await,
            0
        );
        assert_eq!(
            count(
                &p,
                "SELECT count(*) FROM audit_events WHERE command_id=$1",
                LINKED_DENY_KEY
            )
            .await,
            0
        );
        assert_eq!(
            count(
                &p,
                "SELECT count(*) FROM outbox_events WHERE command_id=$1",
                LINKED_DENY_KEY
            )
            .await,
            0
        );

        assert_eq!(
            count(
                &p,
                "SELECT count(*) FROM finance_tax_identities WHERE company_id=$1 AND status='approved'",
                "company"
            )
            .await,
            3
        );
    })
    .await;
}
