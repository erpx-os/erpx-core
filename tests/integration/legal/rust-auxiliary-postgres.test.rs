//! Native auxiliary Legal reads and retention commands over leased PostgreSQL.
//! Every read and command runs in one serializable Holding transaction with the
//! current Company/branch/department/membership scope.
#[path = "../../support/rust-postgres.rs"]
mod fixture;

use erpx_legal_server::public::auxiliary::*;
use erpx_legal_server::public::legal_signing_http::execute_signing;
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderName, HeaderValue, StatusCode, body::to_bytes, header,
};
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, MigrationTrack, PgTransactionError, PgUnitOfWork, TransactionOptions,
    load_migrations, migrate_database,
};
use erpx_platform_shared_server::public::{
    BusinessError, Clock, CommandKey, CompanyId, HoldingId, RecordId, TimestampMillis, UserId,
};
use serde_json::{Value, json};
use sqlx::{AssertSqlSafe, PgConnection};
use std::sync::{Arc, Mutex};

struct FixedClock(i64);

impl Clock for FixedClock {
    fn now(&self) -> TimestampMillis {
        TimestampMillis::new(self.0)
    }
}

fn actor(user: &str, role: &str, permissions: &[&str]) -> LegalAuxiliaryActor {
    LegalAuxiliaryActor {
        user_id: UserId::new(user).unwrap(),
        assignment_id: erpx_platform_shared_server::public::AssignmentId::new(format!(
            "assignment-{user}"
        ))
        .unwrap(),
        holding_id: HoldingId::new("holding-a").unwrap(),
        company_id: CompanyId::new("company-a").unwrap(),
        branch_id: None,
        department_id: None,
        role: role.into(),
        permissions: permissions
            .iter()
            .map(|value| (*value).to_owned())
            .collect(),
    }
}

fn manager() -> LegalAuxiliaryActor {
    actor(
        "user-one",
        "legal_manager",
        &["legal.read", "legal.manage", "legal.destroy"],
    )
}

fn reviewer() -> LegalAuxiliaryActor {
    actor(
        "user-two",
        "legal_manager",
        &["legal.manage", "legal.destroy"],
    )
}

fn ai_manager() -> LegalAuxiliaryActor {
    actor("user-one", "legal_manager", &["legal.read", "legal.ai"])
}

fn ai_authority() -> AiHistoryAuthority {
    AiHistoryAuthority {
        company_enabled: true,
        item_purchased_history: true,
    }
}

fn key(value: &str) -> CommandKey {
    CommandKey::new(value).unwrap()
}

async fn setup(pool: &DatabasePool) {
    let root =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../migrations/postgres");
    let migrations = load_migrations(root, MigrationTrack::HoldingWrite)
        .await
        .unwrap();
    migrate_database(pool, MigrationTrack::HoldingWrite, &migrations)
        .await
        .unwrap();
}

async fn seed(pool: &DatabasePool) {
    sqlx::raw_sql(
        "INSERT INTO organization_nodes(id,kind,slug,display_name,parent_id,company_id,branch_id,status)
         VALUES('company-a','company','company-a','Company A',NULL,'company-a',NULL,'active'),
               ('company-b','company','company-b','Company B',NULL,'company-b',NULL,'active');
         INSERT INTO legal_settings(company_id,enabled,ai_enabled) VALUES('company-a',true,true);
         INSERT INTO legal_items(id,company_id,kind,title,description,classification,country,jurisdiction,language,currency,timezone,priority,due_date,owner_id,created_by,state,version,created_at,updated_at,sla_due_at)
         VALUES
          ('matter-open','company-a','matter','Open matter','','internal','TH','TH','en','THB','Asia/Bangkok','normal','2026-01-10','user-one','user-one','open',1,1000,1000,2000),
          ('request-mine','company-a','request','My request','','internal','TH','TH','en','THB','Asia/Bangkok','normal','2026-02-01','user-one','user-one','submitted',1,1000,1000,2000),
          ('request-other','company-a','request','Other request','','confidential','TH','TH','en','THB','Asia/Bangkok','normal','2026-02-02','user-two','user-two','submitted',1,1000,1000,2000),
          ('contract-secret','company-a','contract','Secret contract','','confidential','TH','TH','en','THB','Asia/Bangkok','normal','2026-03-01','user-two','user-two','active',1,1000,1000,2000),
          ('matter-other','company-b','matter','Other company matter','','internal','TH','TH','en','THB','Asia/Bangkok','normal','2026-01-05','user-nine','user-nine','open',1,1000,1000,2000),
          ('rule-law','company-a','rule','Labour rule','','internal','TH','TH','th','THB','Asia/Bangkok','normal',NULL,'user-one','user-one','active',1,1000,1000,NULL),
          ('matter-archive','company-a','matter','Archived matter','','internal','TH','TH','en','THB','Asia/Bangkok','normal',NULL,'user-one','user-one','archived',1,1000,1000,NULL),
          ('matter-held','company-a','matter','Held matter','','internal','TH','TH','en','THB','Asia/Bangkok','normal',NULL,'user-one','user-one','archived',1,1000,1000,NULL);
         INSERT INTO legal_members(item_id,user_id,access) VALUES('contract-secret','user-one','read');
         INSERT INTO legal_matters(item_id,data) VALUES('matter-open','{}'),('matter-archive','{}'),('matter-held','{}');
         INSERT INTO legal_requests(item_id,data) VALUES('request-mine','{}'),('request-other','{}');
         INSERT INTO legal_contracts(item_id,data) VALUES('contract-secret','{}');
         INSERT INTO legal_rules(item_id,data) VALUES('rule-law','{}');
         INSERT INTO legal_documents(id,item_id,version,name,media_type,checksum,bytes,body,object_key,locked,created_by,created_at)
         VALUES('doc-law','rule-law',1,'labour.pdf','application/pdf','aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa',10,'',NULL,false,'user-one',1000),
               ('doc-archive','matter-archive',1,'evidence.txt','text/plain','aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa',10,'evidence',NULL,false,'user-one',1000),
               ('doc-review','matter-open',1,'review.pdf','application/pdf','aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa',10,'',NULL,false,'user-one',1000);
         INSERT INTO legal_text_reviews(id,company_id,item_id,document_id,document_checksum,extraction_method,state,version,created_by,created_at)
         VALUES('review-one','company-a','matter-open','doc-review','aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa','manual','approved',1,'user-one',1000);
         INSERT INTO legal_source_chunks(id,company_id,item_id,document_id,document_checksum,revision_id,text_review_id,page,page_mapping,section,text,text_checksum)
         VALUES('chunk-review','company-a','matter-open','doc-review','aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa',NULL,'review-one',2,true,'2','The written evidence clause was independently reviewed.','bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb');
         INSERT INTO legal_law_sources(id,company_id,rule_id,title,source_url,state,version,created_by,created_at)
         VALUES('source-law','company-a','rule-law','Labour Protection Act','https://law.example/labour.pdf','active',1,'user-one',1000);
         INSERT INTO legal_law_revisions(id,company_id,rule_id,source_id,document_id,document_checksum,revision_label,published_on,effective_from,effective_until,extraction_method,state,version,created_by,created_at)
         VALUES('revision-law','company-a','rule-law','source-law','doc-law','aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa','2020','2020-01-01','2020-01-01',NULL,'manual','approved',1,'user-one',1000);
         INSERT INTO legal_law_applicability(id,company_id,rule_id,revision_id,applies,basis,state,version,created_by,created_at)
         VALUES('applicability-law','company-a','rule-law','revision-law',true,'Company employs staff','approved',1,'user-one',1000);
         INSERT INTO legal_source_chunks(id,company_id,item_id,document_id,document_checksum,revision_id,text_review_id,page,page_mapping,section,text,text_checksum)
         VALUES('chunk-law','company-a','rule-law','doc-law','aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa','revision-law',NULL,1,true,'1','An employer must provide a written contract clause.','bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb');
         INSERT INTO legal_saved_views(company_id,user_id,name,query) VALUES('company-a','user-one','My view','{\"kind\":\"matter\"}'::jsonb);
         INSERT INTO legal_intake_forms(id,company_id,name,fields,sla_days,state,created_by,version)
         VALUES('form-one','company-a','Intake','[{\"key\":\"subject\",\"label\":\"Subject\",\"required\":true,\"type\":\"text\"}]'::jsonb,5,'approved','user-one',1);
         INSERT INTO legal_authorities(id,item_id,company_id,user_id,document_id,currency,limit_minor,valid_from,valid_until,state,created_by,version)
         VALUES('authority-one','contract-secret','company-a','user-one','doc-law','THB',1000,'2026-01-01','2026-12-31','proposed','user-one',1);
         INSERT INTO legal_ai_proposals(id,item_id,source_version,source_hash,question,state,created_by,created_at)
         VALUES('ai-one','matter-open',1,'cccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccc','What applies?','proposed','user-one',1500);
         INSERT INTO legal_holds(id,item_id,reason,state,created_by,created_at)
         VALUES('hold-one','matter-held','Preserve','active','user-one',1000);",
    )
    .execute(pool.raw())
    .await
    .unwrap();
}

async fn read(
    pool: &DatabasePool,
    actor: LegalAuxiliaryActor,
    read: LegalAuxiliaryRead,
) -> Result<serde_json::Value, PgTransactionError<BusinessError>> {
    PgUnitOfWork::new(pool.clone())
        .run(TransactionOptions::default(), move |connection| {
            let actor = actor.clone();
            let read = read.clone();
            Box::pin(async move {
                let mut ports = PgLegalAuxiliaryReads::new(connection);
                read_auxiliary(&mut ports, &actor, read, &FixedClock(1_794_330_000_000)).await
            })
        })
        .await
}

async fn read_ai_mode(
    pool: &DatabasePool,
    actor: LegalAuxiliaryActor,
    read: LegalAuxiliaryRead,
    mode: AiHistoryPurchaseMode,
) -> Result<serde_json::Value, PgTransactionError<BusinessError>> {
    PgUnitOfWork::new(pool.clone())
        .run(TransactionOptions::default(), move |connection| {
            let actor = actor.clone();
            let read = read.clone();
            Box::pin(async move {
                let mut ports =
                    PgLegalAuxiliaryReads::new(connection).with_ai_history_purchase_mode(mode);
                read_auxiliary(&mut ports, &actor, read, &FixedClock(1_794_330_000_000)).await
            })
        })
        .await
}

async fn grant_image(tx: &mut sqlx::PgConnection) -> Value {
    sqlx::query_scalar(
        "SELECT jsonb_build_object('companyId',company_id,'packageId',package_id,'packageVersion',package_version,'state',state,'startsAt',starts_at,'endsAt',ends_at,'version',version,'reason',reason,'evidence',evidence) FROM company_package_grants WHERE company_id='company-a' AND package_id='legal'",
    )
    .fetch_one(tx)
    .await
    .unwrap()
}

async fn grant_event(tx: &mut sqlx::PgConnection, before: Option<Value>) {
    let after = grant_image(tx).await;
    sqlx::query(
        "INSERT INTO company_package_grant_events(id,company_id,package_id,actor_id,request_hash,before_json,after_json,created_at) VALUES($1,'company-a','legal','synthetic-seed','public-synthetic-request',$2,$3,0)",
    )
    .bind(uuid::Uuid::new_v4().to_string())
    .bind(before)
    .bind(after)
    .execute(tx)
    .await
    .unwrap();
}

fn code(error: PgTransactionError<BusinessError>) -> String {
    match error {
        PgTransactionError::Business(error) => error.code.to_owned(),
        PgTransactionError::Persistence(_) => "PERSISTENCE".into(),
    }
}

/// The native `trust` auxiliary read is the authoritative projection for the
/// TypeScript `trustView` adapter. The transport accepts every field it emits;
/// this case pins the exact field set and its Company isolation so the read
/// family can stay byte-identical after the TS SELECT is deleted.
#[tokio::test]
async fn trust_read_returns_full_authoritative_projection_and_isolates_company() {
    fixture::with_database(2, |pool| async move {
        setup(&pool).await;
        seed(&pool).await;
        sqlx::raw_sql(
            "INSERT INTO legal_trust_material(id,company_id,kind,name,source,content,checksum,state,created_by,approved_by,version,created_at)
             VALUES('trust-one','company-a','root','Root CA','https://ca.example/root','content','checksum-one','approved','user-one','user-two',3,1000),
                    ('trust-other','company-b','root','Other CA','https://ca.example/other','content','checksum-other','approved','user-nine',NULL,1,1000)",
        )
        .execute(pool.raw())
        .await
        .unwrap();
        let actual = read(&pool, manager(), LegalAuxiliaryRead::Trust).await.unwrap();
        let rows = actual.as_array().unwrap();
        assert_eq!(rows.len(), 1, "only the authorized Company's trust material is read");
        let row = &rows[0];
        assert_eq!(row["id"], "trust-one");
        assert_eq!(row["kind"], "root");
        assert_eq!(row["name"], "Root CA");
        assert_eq!(row["source"], "https://ca.example/root");
        assert_eq!(row["checksum"], "checksum-one");
        assert_eq!(row["state"], "approved");
        assert_eq!(row["created_by"], "user-one");
        assert_eq!(row["approved_by"], "user-two");
        assert_eq!(row["version"], 3);
    }).await;
}

/// The native `workspace` auxiliary read is the authoritative projection for the
/// TypeScript `legalWorkspaceView` adapter. The transport accepts every field it
/// emits; this case pins the exact deadlines/assigned field set and their Company
/// + requester isolation so both TS SELECTs can be deleted byte-identically.
#[tokio::test]
async fn workspace_read_returns_full_authoritative_projection_and_isolates_company() {
    fixture::with_database(2, |pool| async move {
        setup(&pool).await;
        seed(&pool).await;
        let actual = read(&pool, manager(), LegalAuxiliaryRead::Workspace)
            .await
            .unwrap();

        // manager() = user-one, company-a. Deadlines: visible, non-terminal, due-dated.
        let deadlines = actual["deadlines"].as_array().unwrap();
        assert_eq!(
            deadlines.len(),
            3,
            "only the authorized Company's non-terminal due items are read"
        );
        let expected = [
            (
                "matter-open",
                "matter",
                "Open matter",
                "open",
                "2026-01-10",
                "user-one",
            ),
            (
                "request-mine",
                "request",
                "My request",
                "submitted",
                "2026-02-01",
                "user-one",
            ),
            (
                "contract-secret",
                "contract",
                "Secret contract",
                "active",
                "2026-03-01",
                "user-two",
            ),
        ];
        for (row, (id, kind, title, state, due, owner)) in deadlines.iter().zip(expected) {
            assert_eq!(row["id"], id);
            assert_eq!(row["kind"], kind);
            assert_eq!(row["title"], title);
            assert_eq!(row["state"], state);
            assert_eq!(row["due_date"], due);
            assert_eq!(row["owner_id"], owner);
            assert_eq!(row["version"], 1);
            assert_eq!(
                row.as_object().unwrap().len(),
                7,
                "transport accepts every authoritative workspace field"
            );
        }
        assert!(
            !deadlines.iter().any(|r| r["id"] == "matter-other"),
            "other Company is isolated"
        );

        // Assigned: requester-owned, non-terminal, ordered by due date with NULLS LAST.
        let assigned = actual["assigned"].as_array().unwrap();
        let ids: Vec<&str> = assigned.iter().map(|r| r["id"].as_str().unwrap()).collect();
        assert_eq!(ids, vec!["matter-open", "request-mine", "rule-law"]);
        assert!(
            !assigned.iter().any(|r| r["id"] == "contract-secret"),
            "another owner's item is not assigned"
        );
        assert_eq!(assigned[2]["due_date"], Value::Null);
        assert_eq!(assigned[0]["owner_id"], "user-one");

        // A lower-privilege requester sees only their own due item in deadlines.
        let requester = read(
            &pool,
            actor("user-one", "legal_requester", &["legal.read"]),
            LegalAuxiliaryRead::Workspace,
        )
        .await
        .unwrap();
        let requester_ids: Vec<&str> = requester["deadlines"]
            .as_array()
            .unwrap()
            .iter()
            .map(|r| r["id"].as_str().unwrap())
            .collect();
        assert_eq!(requester_ids, vec!["request-mine"]);
    })
    .await;
}

#[tokio::test]
async fn document_citation_returns_full_source_and_audits_each_read() {
    fixture::with_database(2, |pool| async move {
        setup(&pool).await;
        seed(&pool).await;
        sqlx::raw_sql("INSERT INTO legal_documents(id,item_id,version,name,media_type,checksum,bytes,body,object_key,locked,created_by,created_at) VALUES('doc-secret','contract-secret',1,'secret.txt','text/plain','aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa',6,'secret',NULL,false,'user-two',1000),('doc-mismatch','matter-open',2,'mismatch.pdf','application/pdf','cccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccc',10,'',NULL,false,'user-one',1000),('doc-object','matter-open',3,'object.pdf','application/pdf','aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa',10,'','unavailable-object',false,'user-one',1000); INSERT INTO legal_text_reviews(id,company_id,item_id,document_id,document_checksum,extraction_method,state,version,created_by,created_at) VALUES('review-mismatch','company-a','matter-open','doc-mismatch','aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa','manual','approved',1,'user-one',1000); INSERT INTO legal_source_chunks(id,company_id,item_id,document_id,document_checksum,revision_id,text_review_id,page,page_mapping,section,text,text_checksum) VALUES('chunk-no-page','company-a','matter-open','doc-review','aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa',NULL,'review-one',2,false,'clause','Unmapped passage','bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb'),('chunk-mismatch','company-a','matter-open','doc-mismatch','aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa',NULL,'review-mismatch',1,true,'clause','Stale passage','bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb')").execute(pool.raw()).await.unwrap();
        let citation = |id: &str| LegalAuxiliaryRead::Citation { id: id.into(), as_of: None };
        let actual = read(&pool, manager(), citation("document:chunk-review")).await.unwrap();
        assert_eq!(actual, json!({"kind":"document","title":"Open matter","name":"review.pdf","item_id":"matter-open","document_id":"doc-review","version":1,"checksum":"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa","page":2,"page_mapping":true,"section":"2","text":"The written evidence clause was independently reviewed.","notice":"Read this immutable original and verify that the cited passage supports the conclusion. Legal interpretation requires independent review."}));
        read(&pool, manager(), citation("document:chunk-review")).await.unwrap();
        let events: i64 = sqlx::query_scalar("SELECT count(*) FROM legal_access_events WHERE item_id='matter-open' AND document_id='doc-review' AND action='document.citation.read' AND actor_id='user-one'").fetch_one(pool.raw()).await.unwrap();
        assert_eq!(events, 2);
        let plain = read(&pool, manager(), citation("doc-archive")).await.unwrap();
        assert_eq!((plain["text"].as_str(), plain["page"].is_null(), plain["page_mapping"].as_bool()), (Some("evidence"), true, Some(false)));
        let unmapped = read(&pool, manager(), citation("document:chunk-no-page")).await.unwrap();
        assert_eq!((unmapped["page"].is_null(), unmapped["page_mapping"].as_bool(), unmapped["text"].as_str()), (true, Some(false), Some("Unmapped passage")));
        assert_eq!(code(read(&pool, manager(), citation("document:chunk-mismatch")).await.unwrap_err()), "LEGAL_CITATION_UNAVAILABLE");
        assert_eq!(code(read(&pool, manager(), citation("doc-object")).await.unwrap_err()), "LEGAL_CITATION_UNAVAILABLE");
        assert_eq!(code(read(&pool, manager(), citation("document:missing")).await.unwrap_err()), "LEGAL_CITATION_UNAVAILABLE");
        assert_eq!(code(read(&pool, manager(), citation("doc-review")).await.unwrap_err()), "LEGAL_CITATION_UNAVAILABLE");
        let outsider = actor("outsider", "legal_manager", &["legal.read"]);
        assert_eq!(code(read(&pool, outsider.clone(), citation("doc-secret")).await.unwrap_err()), "LEGAL_NOT_FOUND");
        assert_eq!(code(read(&pool, outsider, citation("missing-document")).await.unwrap_err()), "LEGAL_NOT_FOUND");
        let mut foreign = manager();
        foreign.company_id = CompanyId::new("company-b").unwrap();
        let foreign_before: (i64, i64) = sqlx::query_as("SELECT version::bigint,(SELECT count(*) FROM legal_access_events WHERE document_id='doc-review' AND action='document.citation.read' AND actor_id='user-one') FROM legal_items WHERE id='matter-open'").fetch_one(pool.raw()).await.unwrap();
        assert_eq!(code(read(&pool, foreign.clone(), citation("document:chunk-review")).await.unwrap_err()), "LEGAL_CITATION_UNAVAILABLE");
        assert_eq!(code(read(&pool, foreign, citation("doc-review")).await.unwrap_err()), "LEGAL_NOT_FOUND");
        let foreign_after: (i64, i64) = sqlx::query_as("SELECT version::bigint,(SELECT count(*) FROM legal_access_events WHERE document_id='doc-review' AND action='document.citation.read' AND actor_id='user-one') FROM legal_items WHERE id='matter-open'").fetch_one(pool.raw()).await.unwrap();
        assert_eq!(foreign_after, foreign_before, "cross-Company citation denial changes no state");
        sqlx::raw_sql("INSERT INTO upload_intents(id,owner_type,owner_id,purpose,original_name,media_type,declared_bytes,actual_bytes,checksum_sha256,staging_key,final_key,status,created_by,expires_at,created_at,updated_at) VALUES('citation-upload','legal','matter-open','legal_document','revoked.pdf','application/pdf',10,10,'aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa','citation-stage','citation-object','ready','user-one',9999999999999,0,0); INSERT INTO attachments(id,upload_id,owner_type,owner_id,purpose,object_key,revision,original_name,media_type,bytes,checksum_sha256,created_by,created_at,company_id,detected_media_type,source_state,scanned_at,scanner_definition_at,revoked_at) VALUES('citation-source','citation-upload','legal','matter-open','legal_document','citation-object',1,'revoked.pdf','application/pdf',10,'aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa','user-one',0,'company-a','application/pdf','available',0,0,1); INSERT INTO attachment_sets(id,company_id,target_type,target_id,component_kind,purpose_key,expected_target_version,policy_version,classification,audience_json,state,created_by,created_at,updated_at,bound_at,bound_command_id) VALUES('citation-set','company-a','legal_item','matter-open','record','legal_document',1,1,'internal','{}','bound','user-one',0,0,0,'citation-binding'); INSERT INTO attachment_links(id,set_id,attachment_id,state,created_by,created_at,expires_at,bound_at,binding_type,binding_id) VALUES('citation-link','citation-set','citation-source','bound','user-one',0,9999999999999,0,'legal_document','citation-revoked'); INSERT INTO legal_documents(id,item_id,version,name,media_type,checksum,bytes,body,object_key,locked,created_by,created_at,attachment_link_id,attachment_source_id) VALUES('citation-revoked','matter-open',4,'revoked.pdf','application/pdf','aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa',10,'','citation-object',false,'user-one',0,'citation-link','citation-source')").execute(pool.raw()).await.unwrap();
        assert_eq!(code(read(&pool, manager(), citation("citation-revoked")).await.unwrap_err()), "LEGAL_CITATION_UNAVAILABLE");
        sqlx::raw_sql("INSERT INTO legal_destructions(id,item_id,policy_id,policy_version,requested_by,state,reason,manifest,created_at) VALUES('citation-disposal','matter-archive','policy',1,'user-one','requested','fixture','{}',0); INSERT INTO legal_disposals(document_id,destruction_id,checksum,disposed_at) VALUES('doc-archive','citation-disposal','aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa',1)").execute(pool.raw()).await.unwrap();
        assert_eq!(code(read(&pool, manager(), citation("doc-archive")).await.unwrap_err()), "LEGAL_DOCUMENT_DISPOSED");
        let law = read(&pool, manager(), LegalAuxiliaryRead::Citation { id:"law:chunk-law".into(), as_of:Some("2026-11-15".into()) }).await.unwrap();
        assert_eq!(law["kind"], "law");
        assert_eq!(law["originalUrl"], "https://law.example/labour.pdf#page=1");
        read(&pool, manager(), LegalAuxiliaryRead::Citation { id:"law:chunk-law".into(), as_of:Some("2026-11-15".into()) }).await.unwrap();
        let law_events:i64=sqlx::query_scalar("SELECT count(*) FROM legal_access_events WHERE document_id='doc-law' AND actor_id='user-one' AND action='law.citation.read'").fetch_one(pool.raw()).await.unwrap();
        assert_eq!(law_events,2);
        let same_clock:i64=sqlx::query_scalar("SELECT count(*) FROM legal_access_events WHERE document_id='doc-law' AND action='law.citation.read' AND created_at=1794330000000").fetch_one(pool.raw()).await.unwrap();
        assert_eq!(same_clock,2);
    }).await;
}

#[tokio::test]
async fn document_citation_retention_executing_uses_legacy_error() {
    fixture::with_database(2, |pool| async move {
        setup(&pool).await; seed(&pool).await;
        sqlx::query("INSERT INTO legal_destructions(id,item_id,policy_id,policy_version,requested_by,state,reason,manifest,created_at) VALUES('citation-executing','matter-archive','policy',1,'user-one','executing','fixture','{}',0)").execute(pool.raw()).await.unwrap();
        let failure=read(&pool,manager(),LegalAuxiliaryRead::Citation{id:"doc-archive".into(),as_of:None}).await.unwrap_err();
        assert_eq!(code(failure),"LEGAL_RETENTION_FROZEN");
        let n:i64=sqlx::query_scalar("SELECT count(*) FROM legal_access_events WHERE document_id='doc-archive'").fetch_one(pool.raw()).await.unwrap();assert_eq!(n,0);
        sqlx::query("UPDATE legal_destructions SET state='completed' WHERE id='citation-executing'").execute(pool.raw()).await.unwrap();
        let failure=read(&pool,manager(),LegalAuxiliaryRead::Citation{id:"doc-archive".into(),as_of:None}).await.unwrap_err();
        assert_eq!(code(failure),"LEGAL_CITATION_UNAVAILABLE");
        sqlx::query("INSERT INTO legal_destructions(id,item_id,policy_id,policy_version,requested_by,state,reason,manifest,created_at) VALUES('law-executing','rule-law','policy',1,'user-one','executing','fixture','{}',0)").execute(pool.raw()).await.unwrap();
        let failure=read(&pool,manager(),LegalAuxiliaryRead::Citation{id:"law:chunk-law".into(),as_of:Some("2026-11-15".into())}).await.unwrap_err();assert_eq!(code(failure),"LEGAL_CITATION_UNAVAILABLE");
    }).await;
}

#[tokio::test]
async fn citation_source_rechecks_owner_drift_and_rolls_back_audit() {
    fixture::with_database(2, |pool| async move {
        setup(&pool).await;
        seed(&pool).await;
        sqlx::query("INSERT INTO legal_documents(id,item_id,version,name,media_type,checksum,bytes,body,created_by,created_at) VALUES('doc-secret','contract-secret',1,'secret','text/plain','aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa',1,'secret','user-two',0)").execute(pool.raw()).await.unwrap();
        sqlx::query("UPDATE legal_items SET updated_at=9007199254740992 WHERE id='matter-open'").execute(pool.raw()).await.unwrap();
        let mut tx = pool.raw().begin().await.unwrap();
        sqlx::query("SET TRANSACTION ISOLATION LEVEL SERIALIZABLE").execute(&mut *tx).await.unwrap();
        assert!(inspect_legal_citation_source(&mut tx, &manager(), "document:chunk-review").await.is_err());
        lock_legal_citation_sources(&mut tx).await.unwrap();
        let doc = inspect_legal_citation_source(&mut tx, &manager(), "document:chunk-review").await.unwrap().unwrap();
        let law = inspect_legal_citation_source(&mut tx, &manager(), "law:chunk-law").await.unwrap().unwrap();
        assert_eq!((doc.item_id(), doc.document_id(), doc.kind()), ("matter-open", "doc-review", "matter"));
        assert!(inspect_legal_citation_source(&mut tx, &actor("outsider", "legal_manager", &["legal.read"]), "doc-secret").await.unwrap().is_none());
        let mut ports = PgLegalAuxiliaryReads::new(&mut tx);
        read_auxiliary(&mut ports, &manager(), LegalAuxiliaryRead::Citation { id:"document:chunk-review".into(), as_of:None }, &FixedClock(100)).await.unwrap();
        let audit = ports.take_citation_audit().await.unwrap();
        audit.require_current(&mut tx).await.unwrap();
        sqlx::query("SAVEPOINT audit_tamper").execute(&mut *tx).await.unwrap();
        assert!(sqlx::query("UPDATE legal_access_events SET action='forged' WHERE document_id='doc-review'").execute(&mut *tx).await.is_err());
        sqlx::query("ROLLBACK TO SAVEPOINT audit_tamper").execute(&mut *tx).await.unwrap();
        audit.require_current(&mut tx).await.unwrap();
        doc.require_current(&mut tx).await.unwrap();
        law.require_current(&mut tx).await.unwrap();
        sqlx::query("SAVEPOINT source_drift").execute(&mut *tx).await.unwrap();
        sqlx::query("UPDATE legal_items SET title='changed' WHERE id='matter-open'").execute(&mut *tx).await.unwrap();
        assert!(doc.require_current(&mut tx).await.is_err());
        sqlx::query("ROLLBACK TO SAVEPOINT source_drift").execute(&mut *tx).await.unwrap();
        sqlx::query("UPDATE legal_items SET updated_at=9007199254740993 WHERE id='matter-open'").execute(&mut *tx).await.unwrap();
        assert!(doc.require_current(&mut tx).await.is_err());
        sqlx::query("ROLLBACK TO SAVEPOINT source_drift").execute(&mut *tx).await.unwrap();
        sqlx::query("INSERT INTO legal_law_applicability(id,company_id,rule_id,revision_id,applies,basis,state,version,created_by,created_at) VALUES('new-applicability','company-a','rule-law','revision-law',false,'changed','approved',1,'user-one',2000)").execute(&mut *tx).await.unwrap();
        assert!(law.require_current(&mut tx).await.is_err());
        tx.rollback().await.unwrap();
        let events:i64=sqlx::query_scalar("SELECT count(*) FROM legal_access_events WHERE document_id='doc-review' AND action='document.citation.read'").fetch_one(pool.raw()).await.unwrap();
        assert_eq!(events,0);
        let mut tx=pool.raw().begin().await.unwrap();
        sqlx::query("SET TRANSACTION ISOLATION LEVEL SERIALIZABLE").execute(&mut *tx).await.unwrap();
        sqlx::query("SAVEPOINT before_citation_lock").execute(&mut *tx).await.unwrap();
        lock_legal_citation_sources(&mut tx).await.unwrap();
        assert!(doc.require_current(&mut tx).await.is_err());
        assert!(audit.require_current(&mut tx).await.is_err());
        let source=inspect_legal_citation_source(&mut tx,&manager(),"document:chunk-review").await.unwrap().unwrap();
        sqlx::query("ROLLBACK TO SAVEPOINT before_citation_lock").execute(&mut *tx).await.unwrap();
        assert!(source.require_current(&mut tx).await.is_err());
        tx.rollback().await.unwrap();
    }).await;
}

#[tokio::test]
async fn citation_audit_rejects_suppressed_or_altered_insert() {
    fixture::with_database(2, |pool| async move {
        setup(&pool).await; seed(&pool).await;
        let mut tx=pool.raw().begin().await.unwrap();
        sqlx::query("SET TRANSACTION ISOLATION LEVEL SERIALIZABLE").execute(&mut *tx).await.unwrap();
        lock_legal_citation_sources(&mut tx).await.unwrap();
        sqlx::query("SAVEPOINT before_trigger").execute(&mut *tx).await.unwrap();
        sqlx::raw_sql("CREATE FUNCTION pg_temp.suppress_citation() RETURNS trigger LANGUAGE plpgsql AS $$ BEGIN RETURN NULL; END $$; CREATE TRIGGER test_suppress_citation BEFORE INSERT ON legal_access_events FOR EACH ROW EXECUTE FUNCTION pg_temp.suppress_citation()").execute(&mut *tx).await.unwrap();
        let mut ports=PgLegalAuxiliaryReads::new(&mut tx);
        assert!(read_auxiliary(&mut ports,&manager(),LegalAuxiliaryRead::Citation{id:"document:chunk-review".into(),as_of:None},&FixedClock(100)).await.is_err());
        assert!(ports.take_citation_audit().await.is_err());
        sqlx::query("ROLLBACK TO SAVEPOINT before_trigger").execute(&mut *tx).await.unwrap();
        sqlx::raw_sql("CREATE FUNCTION pg_temp.alter_citation() RETURNS trigger LANGUAGE plpgsql AS $$ BEGIN NEW.actor_id='forged'; RETURN NEW; END $$; CREATE TRIGGER test_alter_citation BEFORE INSERT ON legal_access_events FOR EACH ROW EXECUTE FUNCTION pg_temp.alter_citation()").execute(&mut *tx).await.unwrap();
        let mut ports=PgLegalAuxiliaryReads::new(&mut tx);
        assert!(read_auxiliary(&mut ports,&manager(),LegalAuxiliaryRead::Citation{id:"document:chunk-review".into(),as_of:None},&FixedClock(100)).await.is_err());
        let remaining:i64=sqlx::query_scalar("SELECT count(*) FROM legal_access_events WHERE document_id='doc-review'").fetch_one(&mut *tx).await.unwrap();assert_eq!(remaining,0);
        tx.rollback().await.unwrap();
        let events:i64=sqlx::query_scalar("SELECT count(*) FROM legal_access_events WHERE document_id='doc-review'").fetch_one(pool.raw()).await.unwrap();assert_eq!(events,0);
    }).await;
}

#[tokio::test]
async fn auxiliary_reads_keep_company_membership_and_requester_scope() {
    fixture::with_database(2, |pool| async move {
        setup(&pool).await;
        seed(&pool).await;

        let workspace = read(&pool, manager(), LegalAuxiliaryRead::Workspace)
            .await
            .unwrap();
        let ids: Vec<&str> = workspace["deadlines"]
            .as_array()
            .unwrap()
            .iter()
            .map(|row| row["id"].as_str().unwrap())
            .collect();
        assert_eq!(ids, vec!["matter-open", "request-mine", "contract-secret"]);
        assert!(!ids.contains(&"matter-other"));
        assert!(!ids.contains(&"request-other"));

        let assigned: Vec<&str> = workspace["assigned"]
            .as_array()
            .unwrap()
            .iter()
            .map(|row| row["id"].as_str().unwrap())
            .collect();
        assert!(assigned.contains(&"matter-open"));
        assert!(!assigned.contains(&"contract-secret"));

        let requester = read(
            &pool,
            actor("user-one", "legal_requester", &["legal.read"]),
            LegalAuxiliaryRead::Workspace,
        )
        .await
        .unwrap();
        let requester_ids: Vec<&str> = requester["deadlines"]
            .as_array()
            .unwrap()
            .iter()
            .map(|row| row["id"].as_str().unwrap())
            .collect();
        assert_eq!(requester_ids, vec!["request-mine"]);

        // The native `reports` read is the authoritative projection for the
        // TypeScript `legalReports` adapter. Pin its exact field set, workflow
        // order and Company/membership isolation so the seven TS SELECTs can be
        // deleted byte-identically.
        let reports = read(&pool, manager(), LegalAuxiliaryRead::Reports)
            .await
            .unwrap();
        assert_eq!(reports.as_object().unwrap().len(), 8);
        assert_eq!(reports["asOf"].as_i64().unwrap(), 1_794_330_000_000);
        let workflows = reports["workflows"].as_array().unwrap();
        let categories = [
            "case_event", "compliance_action", "privacy_case", "corporate_action", "ip_action",
            "counsel_entry", "schedule", "custody", "policy_ack", "intake",
        ];
        assert_eq!(workflows.len(), categories.len());
        for (row, category) in workflows.iter().zip(categories) {
            assert_eq!(row.as_object().unwrap().len(), 2);
            assert_eq!(row["category"], category);
            for line in row["rows"].as_array().unwrap() {
                assert_eq!(line.as_object().unwrap().len(), 3);
            }
        }
        for (field, width) in [
            ("registers", 5usize), ("upcoming", 6), ("costs", 3),
            ("access", 5), ("jobs", 7), ("invitations", 6),
        ] {
            assert!(reports[field].is_array(), "{field} must be an array");
            for row in reports[field].as_array().unwrap() {
                assert_eq!(row.as_object().unwrap().len(), width, "{field} must carry every authoritative field");
            }
        }
        let report_ids: Vec<&str> = reports["access"]
            .as_array()
            .unwrap()
            .iter()
            .map(|row| row["id"].as_str().unwrap())
            .collect();
        assert!(report_ids.contains(&"matter-open"));
        assert!(report_ids.contains(&"request-mine"));
        assert!(report_ids.contains(&"contract-secret"));
        assert!(!report_ids.contains(&"matter-other"));
        assert!(!report_ids.contains(&"request-other"));
        let requester_reports = read(
            &pool,
            actor("user-one", "legal_requester", &["legal.read"]),
            LegalAuxiliaryRead::Reports,
        )
        .await
        .unwrap();
        let requester_ids: Vec<&str> = requester_reports["access"]
            .as_array()
            .unwrap()
            .iter()
            .map(|row| row["id"].as_str().unwrap())
            .collect();
        assert_eq!(requester_ids, vec!["request-mine"]);
        let denied = read(&pool, reviewer(), LegalAuxiliaryRead::Reports)
            .await
            .unwrap_err();
        assert_eq!(code(denied), "PERMISSION_REQUIRED");

        // A confidential record is readable through membership only.
        let retention = read(
            &pool,
            manager(),
            LegalAuxiliaryRead::Retention {
                id: Some("contract-secret".into()),
            },
        )
        .await
        .unwrap();
        // The native `retention` read is the authoritative projection for the
        // TypeScript `retentionView` adapter. Pin its exact top-level field set
        // so the three view TS SELECTs can be deleted byte-identically.
        assert_eq!(retention.as_object().unwrap().len(), 3);
        assert!(retention["policies"].is_array());
        assert!(retention["requests"].is_array());
        assert!(retention["assignment"].is_null());
        let retention_list = read(&pool, manager(), LegalAuxiliaryRead::Retention { id: None })
            .await
            .unwrap();
        assert_eq!(retention_list.as_object().unwrap().len(), 3);
        assert!(retention_list["policies"].is_array());
        assert!(retention_list["requests"].as_array().unwrap().is_empty());
        assert!(retention_list["assignment"].is_null());
        let outsider = read(
            &pool,
            actor("user-three", "legal_manager", &["legal.read"]),
            LegalAuxiliaryRead::Retention {
                id: Some("contract-secret".into()),
            },
        )
        .await
        .unwrap_err();
        assert_eq!(code(outsider), "NOT_FOUND");

        let governance = read(
            &pool,
            manager(),
            LegalAuxiliaryRead::Governance {
                id: Some("contract-secret".into()),
            },
        )
        .await
        .unwrap();
        // The native `governance` read is the authoritative projection for the
        // TypeScript `governanceView` adapter. Pin its exact top-level field set
        // so the three view TS SELECTs can be deleted byte-identically.
        assert_eq!(governance.as_object().unwrap().len(), 3);
        assert_eq!(governance["forms"].as_array().unwrap().len(), 1);
        assert_eq!(governance["forms"][0]["fields"][0]["key"], "subject");
        assert_eq!(governance["authorities"].as_array().unwrap().len(), 1);
        assert_eq!(governance["settings"]["enabled"], true);
        let governance_list = read(&pool, manager(), LegalAuxiliaryRead::Governance { id: None })
            .await
            .unwrap();
        assert_eq!(governance_list.as_object().unwrap().len(), 3);
        assert_eq!(governance_list["forms"].as_array().unwrap().len(), 1);
        assert!(governance_list["authorities"].as_array().unwrap().is_empty());
        assert_eq!(governance_list["settings"]["enabled"], true);

        sqlx::raw_sql(
            "INSERT INTO legal_native_references(item_id,target_module,target_id,ordinal,created_by,created_at)
             VALUES('matter-open','commerce_order','order-one',0,'user-one',1000)",
        )
        .execute(pool.raw())
        .await
        .unwrap();
        let references = read(
            &pool,
            manager(),
            LegalAuxiliaryRead::References {
                item_id: "matter-open".into(),
            },
        )
        .await
        .unwrap();
        // The native `references` read is the authoritative projection for the
        // TypeScript `legalReferences` adapter. Pin its exact field set so the
        // view TS SELECT can be deleted byte-identically.
        assert_eq!(references.as_array().unwrap().len(), 1);
        assert_eq!(references[0].as_object().unwrap().len(), 2);
        assert_eq!(references[0]["target_module"], "commerce_order");
        assert_eq!(references[0]["target_id"], "order-one");

        assert!(read(&pool, manager(), LegalAuxiliaryRead::Trust)
            .await
            .unwrap()
            .as_array()
            .unwrap()
            .is_empty());
        let views = read(&pool, manager(), LegalAuxiliaryRead::SavedViews)
            .await
            .unwrap();
        // The native `views` read is the authoritative projection for the
        // TypeScript `savedViews` adapter. Pin its exact field set so the
        // view TS SELECT can be deleted byte-identically.
        assert_eq!(views.as_array().unwrap().len(), 1);
        assert_eq!(views[0].as_object().unwrap().len(), 2);
        assert_eq!(views[0]["name"], "My view");
        assert_eq!(views[0]["query"]["kind"], "matter");
        let history = read(
            &pool,
            ai_manager(),
            LegalAuxiliaryRead::ai_history("matter-open", ai_authority()),
        )
        .await
        .unwrap();
        assert_eq!(history[0]["id"], "ai-one");

        // The owner read requires its exact permission and a current Company.
        let denied = read(
            &pool,
            actor("user-one", "legal_manager", &[]),
            LegalAuxiliaryRead::Reports,
        )
        .await
        .unwrap_err();
        assert_eq!(code(denied), "PERMISSION_REQUIRED");
    })
    .await;
}

#[tokio::test]
async fn law_corpus_reads_require_approved_applicability_and_audit_the_access() {
    fixture::with_database(2, |pool| async move {
        setup(&pool).await;
        seed(&pool).await;

        let corpus = read(
            &pool,
            manager(),
            LegalAuxiliaryRead::LawCorpus {
                rule_id: Some("rule-law".into()),
            },
        )
        .await
        .unwrap();
        assert_eq!(corpus["sources"].as_array().unwrap().len(), 1);
        assert_eq!(corpus["revisions"].as_array().unwrap().len(), 1);
        assert_eq!(corpus["applicability"].as_array().unwrap().len(), 1);
        assert_eq!(corpus["chunks"].as_array().unwrap().len(), 1);
        assert_eq!(corpus["chunks"][0]["id"], "chunk-law");
        assert!(corpus["notice"].as_str().unwrap().contains("independently reviewed"));

        let knowledge = read(
            &pool,
            manager(),
            LegalAuxiliaryRead::Knowledge {
                query: "contract clause".into(),
                as_of: Some("2026-01-01".into()),
                item_id: None,
            },
        )
        .await
        .unwrap();
        assert_eq!(knowledge["conflicts"], 0);
        assert_eq!(knowledge["sources"][0]["kind"], "law");
        assert_eq!(knowledge["sources"][0]["item_id"], "rule-law");
        assert_eq!(knowledge["asOf"], "2026-01-01");
        // The native `knowledge` read is the authoritative projection for the
        // TypeScript lawKnowledge/legalKnowledge adapters. Pin its exact
        // top-level field set, including the authored-item presenter read.
        assert_eq!(knowledge.as_object().unwrap().len(), 6);
        for field in [
            "query",
            "asOf",
            "sources",
            "conflicts",
            "notice",
            "authoredItems",
        ] {
            assert!(knowledge.get(field).is_some(), "missing {field}");
        }
        assert!(knowledge["authoredItems"].as_array().unwrap().is_empty());

        // Pin the exact authored-item projection consumed by the TypeScript
        // `retrieveLegalAiEvidence` presenter, so its view SELECT can be deleted.
        sqlx::raw_sql(
            "INSERT INTO legal_documents(id,item_id,version,name,media_type,checksum,bytes,body,created_by,created_at)
             VALUES('doc-authored','matter-open',5,'notes.txt','text/plain','bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb',10,'native authored clause','user-one',1000)",
        )
        .execute(pool.raw())
        .await
        .unwrap();
        let authored_item = read(
            &pool,
            manager(),
            LegalAuxiliaryRead::Knowledge {
                query: "draft".into(),
                as_of: None,
                item_id: Some("matter-open".into()),
            },
        )
        .await
        .unwrap();
        let authored_items = authored_item["authoredItems"].as_array().unwrap();
        assert_eq!(authored_items.len(), 1);
        assert_eq!(authored_items[0].as_object().unwrap().len(), 13);
        assert_eq!(authored_items[0]["id"], "doc-authored");
        assert_eq!(authored_items[0]["sourceId"], "doc-authored");
        assert_eq!(authored_items[0]["kind"], "document");
        assert_eq!(authored_items[0]["item_id"], "matter-open");
        assert_eq!(authored_items[0]["document_id"], "doc-authored");
        assert_eq!(authored_items[0]["version"], 5);
        assert_eq!(authored_items[0]["excerpt"], "native authored clause");

        // An item outside the selected Company never resolves to a row.
        let hidden = read(
            &pool,
            manager(),
            LegalAuxiliaryRead::Knowledge {
                query: "draft".into(),
                as_of: None,
                item_id: Some("matter-other".into()),
            },
        )
        .await
        .unwrap();
        assert!(hidden["authoredItems"].as_array().unwrap().is_empty());

        let reviewed = read(
            &pool,
            manager(),
            LegalAuxiliaryRead::Knowledge {
                query: "written evidence".into(),
                as_of: Some("2026-01-01".into()),
                item_id: None,
            },
        )
        .await
        .unwrap();
        assert!(reviewed["sources"]
            .as_array()
            .unwrap()
            .iter()
            .any(|source| source["sourceId"] == "document:chunk-review" && source["kind"] == "document"));

        let authored = read(
            &pool,
            manager(),
            LegalAuxiliaryRead::Knowledge {
                query: "evidence".into(),
                as_of: Some("2026-01-01".into()),
                item_id: None,
            },
        )
        .await
        .unwrap();
        assert!(authored["sources"]
            .as_array()
            .unwrap()
            .iter()
            .any(|source| source["document_id"] == "doc-archive" && source["kind"] == "document"));

        let citation = read(
            &pool,
            manager(),
            LegalAuxiliaryRead::LawCitation {
                id: "law:chunk-law".into(),
                as_of: Some("2026-01-01".into()),
            },
        )
        .await
        .unwrap();
        assert_eq!(citation["id"], "chunk-law");
        assert_eq!(citation["href"], "/legal?record=rule-law");
        assert!(citation["originalUrl"].as_str().unwrap().ends_with("#page=1"));

        let audited = sqlx::query_scalar::<_, i64>(
            "SELECT count(*) FROM legal_access_events WHERE action='law.citation.read' AND actor_id='user-one'",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(audited, 1);

        // An unapproved revision is not evidence, even when the chunk exists.
        sqlx::query("UPDATE legal_law_revisions SET state='pending' WHERE id='revision-law'")
            .execute(pool.raw())
            .await
            .unwrap();
        let excluded = read(
            &pool,
            manager(),
            LegalAuxiliaryRead::Knowledge {
                query: "contract clause".into(),
                as_of: Some("2026-01-01".into()),
                item_id: None,
            },
        )
        .await
        .unwrap();
        assert!(excluded["sources"].as_array().unwrap().is_empty());
        assert_eq!(excluded["conflicts"], 0);
    })
    .await;
}

#[tokio::test]
async fn retention_commands_retain_independence_replay_and_audit_effects() {
    fixture::with_database(2, |pool| async move {
        setup(&pool).await;
        seed(&pool).await;

        let create = json!({"action":"retention.policy","name":"Seven year retention","days":1,"reason":"Group retention policy"});
        let created = execute_retention(
            &pool,
            &manager(),
            &key("retention-policy-one"),
            &hash(&create),
            &create,
            1_000,
        )
        .await
        .unwrap();
        let policy_id = created["policyId"].as_str().unwrap().to_owned();

        let approve = json!({"action":"retention.approve-policy","policyId":policy_id,"policyVersion":1,"reason":"Independent approval"});
        let approved = execute_retention(
            &pool,
            &reviewer(),
            &key("retention-approve-one"),
            &hash(&approve),
            &approve,
            1_001,
        )
        .await
        .unwrap();
        assert_eq!(approved["policyId"], policy_id);

        // The creator cannot approve their own policy.
        let other = json!({"action":"retention.policy","name":"Second policy","days":1,"reason":"Group retention policy"});
        let second = execute_retention(
            &pool,
            &manager(),
            &key("retention-policy-two"),
            &hash(&other),
            &other,
            1_002,
        )
        .await
        .unwrap();
        let self_approve = json!({"action":"retention.approve-policy","policyId":second["policyId"],"policyVersion":1,"reason":"Not independent"});
        let error = execute_retention(
            &pool,
            &manager(),
            &key("retention-approve-two"),
            &hash(&self_approve),
            &self_approve,
            1_003,
        )
        .await
        .unwrap_err();
        assert_eq!(code(error), "LEGAL_INDEPENDENT_REVIEW");

        let assign = json!({"action":"retention.assign","id":"matter-archive","expectedVersion":1,"policyId":policy_id,"reason":"Closed matter"});
        let assigned = execute_retention(
            &pool,
            &manager(),
            &key("retention-assign-one"),
            &hash(&assign),
            &assign,
            1_004,
        )
        .await
        .unwrap();
        assert_eq!(assigned["version"], 2);
        // The same key and body replays the retained result without another write.
        let replay = execute_retention(
            &pool,
            &manager(),
            &key("retention-assign-one"),
            &hash(&assign),
            &assign,
            1_005,
        )
        .await
        .unwrap();
        assert_eq!(replay, assigned);
        let retry_before: (i64, i64, i64, i64, i64) = sqlx::query_as(
            "SELECT (SELECT count(*) FROM command_receipts),(SELECT count(*) FROM audit_events),(SELECT count(*) FROM outbox_events),(SELECT count(*) FROM legal_events WHERE item_id='matter-archive'),(SELECT version::bigint FROM legal_items WHERE id='matter-archive')",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        let changed_actor = execute_retention(
            &pool,
            &reviewer(),
            &key("retention-assign-one"),
            &hash(&assign),
            &assign,
            1_005,
        )
        .await
        .unwrap_err();
        assert_eq!(code(changed_actor), "IDEMPOTENCY_CONFLICT");
        let mut foreign = manager();
        foreign.company_id = CompanyId::new("company-b").unwrap();
        let cross_company = execute_retention(
            &pool,
            &foreign,
            &key("retention-policy-one"),
            &hash(&create),
            &create,
            1_005,
        )
        .await
        .unwrap_err();
        assert_eq!(code(cross_company), "IDEMPOTENCY_CONFLICT");
        let invisible = execute_retention(
            &pool,
            &foreign,
            &key("retention-assign-one"),
            &hash(&assign),
            &assign,
            1_005,
        )
        .await
        .unwrap_err();
        assert_eq!(code(invisible), "NOT_FOUND");
        let retry_after: (i64, i64, i64, i64, i64) = sqlx::query_as(
            "SELECT (SELECT count(*) FROM command_receipts),(SELECT count(*) FROM audit_events),(SELECT count(*) FROM outbox_events),(SELECT count(*) FROM legal_events WHERE item_id='matter-archive'),(SELECT version::bigint FROM legal_items WHERE id='matter-archive')",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(retry_after, retry_before);

        let request = json!({"action":"retention.request","id":"matter-archive","expectedVersion":2,"reason":"Retention elapsed"});
        let requested = execute_retention(
            &pool,
            &manager(),
            &key("retention-request-one"),
            &hash(&request),
            &request,
            86_500_000,
        )
        .await
        .unwrap();
        assert_eq!(requested["version"], 3);
        let destruction: String = sqlx::query_scalar(
            "SELECT id FROM legal_destructions WHERE item_id='matter-archive'",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert!(!destruction.is_empty());

        let approve_destruction = json!({"action":"retention.approve","id":"matter-archive","expectedVersion":3,"requestId":destruction,"confirmation":destruction,"reason":"Independent authorization"});
        let approved = execute_retention(
            &pool,
            &reviewer(),
            &key("retention-approve-destruction"),
            &hash(&approve_destruction),
            &approve_destruction,
            86_500_001,
        )
        .await
        .unwrap();
        assert_eq!(approved["version"], 4);
        let row: (String, Option<String>, i64) = sqlx::query_as(
            "SELECT state,approved_by,version::bigint FROM legal_destructions WHERE item_id='matter-archive'",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(row, ("approved".to_owned(), Some("user-two".to_owned()), 2));
        assert_eq!(
            sqlx::query_scalar::<_, i64>("SELECT version::bigint FROM legal_items WHERE id='matter-archive'")
                .fetch_one(pool.raw())
                .await
                .unwrap(),
            4
        );
        // policy create, policy approve, policy create two, assign, request, approve
        assert_eq!(
            sqlx::query_scalar::<_, i64>("SELECT count(*) FROM command_receipts")
                .fetch_one(pool.raw())
                .await
                .unwrap(),
            6
        );
        assert_eq!(
            sqlx::query_scalar::<_, i64>("SELECT count(*) FROM audit_events")
                .fetch_one(pool.raw())
                .await
                .unwrap(),
            6
        );
        assert_eq!(
            sqlx::query_scalar::<_, i64>("SELECT count(*) FROM outbox_events")
                .fetch_one(pool.raw())
                .await
                .unwrap(),
            6
        );
        // assign, request and approve advance the record and append one event.
        assert_eq!(
            sqlx::query_scalar::<_, i64>("SELECT count(*) FROM legal_events WHERE item_id='matter-archive'")
                .fetch_one(pool.raw())
                .await
                .unwrap(),
            3
        );

        // An active hold blocks the destruction request.
        let assign_held = json!({"action":"retention.assign","id":"matter-held","expectedVersion":1,"policyId":policy_id,"reason":"Closed matter"});
        execute_retention(
            &pool,
            &manager(),
            &key("retention-assign-held"),
            &hash(&assign_held),
            &assign_held,
            1_006,
        )
        .await
        .unwrap();
        let request_held = json!({"action":"retention.request","id":"matter-held","expectedVersion":2,"reason":"Retention elapsed"});
        let error = execute_retention(
            &pool,
            &manager(),
            &key("retention-request-held"),
            &hash(&request_held),
            &request_held,
            86_500_002,
        )
        .await
        .unwrap_err();
        assert_eq!(code(error), "LEGAL_RETENTION_HOLD");
        assert_eq!(
            sqlx::query_scalar::<_, i64>("SELECT count(*) FROM legal_destructions WHERE item_id='matter-held'")
                .fetch_one(pool.raw())
                .await
                .unwrap(),
            0
        );

        // An unrelated Company cannot read or act on the policy.
        let mut outsider = manager();
        outsider.company_id = CompanyId::new("company-b").unwrap();
        let error = execute_retention(
            &pool,
            &outsider,
            &key("retention-assign-other"),
            &hash(&assign),
            &assign,
            1_007,
        )
        .await
        .unwrap_err();
        assert_eq!(code(error), "NOT_FOUND");
    })
    .await;
}

struct RetentionBackend {
    calls: Mutex<Vec<(String, String, i64)>>,
}

impl LegalRetentionHttpBackend for RetentionBackend {
    fn resolve_actor<'a>(
        &'a self,
        _: LegalRetentionHttpSessionRequest<'a>,
    ) -> LegalRetentionActorFuture<'a> {
        Box::pin(async { Ok(manager()) })
    }

    fn command<'a>(
        &'a self,
        request: LegalRetentionHttpCommandRequest<'a>,
    ) -> LegalRetentionHttpFuture<'a> {
        self.calls.lock().unwrap().push((
            request.actor.user_id.as_str().to_owned(),
            request.command.action.operation().to_owned(),
            request.now,
        ));
        let actor = request.actor.clone();
        let key = request.key.clone();
        let request_hash = request.request_hash.to_owned();
        let raw = request.raw.clone();
        let pool = request.pool.clone();
        Box::pin(async move {
            execute_retention(&pool, &actor, &key, &request_hash, &raw, request.now)
                .await
                .map_err(legal_retention_business_error)
        })
    }
}

fn retention_headers(origin: Option<&str>, key: Option<&str>) -> HeaderMap {
    let mut headers = HeaderMap::new();
    headers.insert(header::HOST, HeaderValue::from_static("acme.example"));
    if let Some(origin) = origin {
        headers.insert(header::ORIGIN, HeaderValue::from_str(origin).unwrap());
    }
    if let Some(key) = key {
        headers.insert(
            HeaderName::from_static("idempotency-key"),
            HeaderValue::from_str(key).unwrap(),
        );
    }
    headers
}

#[tokio::test]
async fn retention_router_receives_actor_and_pool_and_serves_the_native_family() {
    fixture::with_database(2, |pool| async move {
        setup(&pool).await;
        seed(&pool).await;
        let backend = Arc::new(RetentionBackend {
            calls: Mutex::new(Vec::new()),
        });
        let service = LegalRetentionHttpService::new(vec![LegalRetentionHttpTarget {
            host: "acme.example".into(),
            holding_slug: "acme".into(),
            origin: "https://acme.example".into(),
            pool: pool.clone(),
            clock: Arc::new(FixedClock(1_794_330_000_000)),
            backend: backend.clone(),
        }])
        .unwrap();

        let body = json!({
            "action":"retention.policy",
            "name":"HTTP seven year policy",
            "days":1,
            "reason":"Group retention policy"
        })
        .to_string()
        .into_bytes();
        let response = service
            .command(
                "acme.example",
                "acme",
                &retention_headers(Some("https://acme.example"), Some("retention-http-one")),
                &body,
            )
            .await;
        let (parts, response_body) = response.into_parts();
        assert_eq!(parts.status, StatusCode::OK);
        assert_eq!(parts.headers.get(header::CACHE_CONTROL).unwrap(), "private, no-store");
        let value: Value =
            serde_json::from_slice(&to_bytes(response_body, 8192).await.unwrap()).unwrap();
        assert_eq!(
            value["data"]["policyId"],
            "retention-retention-http-one"
        );
        // The backend received the proof-derived actor, the caller pool and the
        // service clock; the router itself never executes the command.
        assert_eq!(
            backend.calls.lock().unwrap().as_slice(),
            [(
                "user-one".to_owned(),
                "retention.policy".to_owned(),
                1_794_330_000_000
            )]
        );
        assert_eq!(
            sqlx::query_scalar::<_, i64>(
                "SELECT count(*) FROM legal_retention_policies WHERE id='retention-retention-http-one'"
            )
            .fetch_one(pool.raw())
            .await
            .unwrap(),
            1
        );

        // Same key + body replays the retained result through the same contract.
        let replay = service
            .command(
                "acme.example",
                "acme",
                &retention_headers(Some("https://acme.example"), Some("retention-http-one")),
                &body,
            )
            .await;
        let (parts, response_body) = replay.into_parts();
        assert_eq!(parts.status, StatusCode::OK);
        let value: Value =
            serde_json::from_slice(&to_bytes(response_body, 8192).await.unwrap()).unwrap();
        assert_eq!(value["data"]["policyId"], "retention-retention-http-one");

        // Transport failures never reach the backend.
        let cases = [
            (
                retention_headers(Some("https://other.example"), Some("retention-http-two")),
                body.clone(),
                StatusCode::FORBIDDEN,
            ),
            (
                retention_headers(Some("https://acme.example"), None),
                body.clone(),
                StatusCode::UNPROCESSABLE_ENTITY,
            ),
            (
                retention_headers(Some("https://acme.example"), Some("retention-http-three")),
                json!({"action":"trust.add","reason":"Not retention"}).to_string().into_bytes(),
                StatusCode::UNPROCESSABLE_ENTITY,
            ),
        ];
        for (headers, body, expected) in cases {
            let response = service.command("acme.example", "acme", &headers, &body).await;
            assert_eq!(response.into_parts().0.status, expected);
        }
        let unknown_holding = service
            .command(
                "acme.example",
                "other",
                &retention_headers(Some("https://acme.example"), Some("retention-http-four")),
                &body,
            )
            .await;
        assert_eq!(unknown_holding.into_parts().0.status, StatusCode::NOT_FOUND);
        assert_eq!(backend.calls.lock().unwrap().len(), 2);
    })
    .await;
}

fn hash(body: &serde_json::Value) -> String {
    erpx_legal_server::public::legal_records::sha256_hex(body.to_string().as_bytes())
}

#[allow(dead_code)]
fn _types(connection: &mut PgConnection) {
    let _: AssertSqlSafe<&str> = AssertSqlSafe("SELECT 1");
    let _ = connection;
    let _ = RecordId::new("id").unwrap();
}

mod destruction {
    //! Native-seeded destruction journal/retry tests. The bridge below is a test
    //! oracle for control/Files effects; it is not a production authority adapter.
    use super::fixture;

    use erpx_legal_server::public::auxiliary::{LegalRetentionPorts, PgLegalRetention};
    use erpx_legal_server::public::{
        CurrentDestructionSource, DestructionLedgerEntry, LegalDestructionExecution,
        LegalDestructionJournal, LegalDestructionManifest, LegalQueuedIdentity, LegalRetentionUnit,
        LockedDestructionSource, PgLegalDestructionBridge, PgLegalDestructionManifestBridge,
        RetirementRecord,
        execute_legal_destruction, execute_with_sources, journal_legal_destruction,
        prepare_legal_destruction_manifest, read_legal_queued_authority,
    };
    use erpx_platform_runtime_server::public::postgres::{
        DatabasePool, MigrationTrack, PersistenceError, PgTransactionError, PgUnitOfWork,
        TransactionOptions, load_migrations, migrate_database,
    };
    use erpx_platform_shared_server::public::{BusinessError, IdentifierSource, RecordId};
    use sqlx::PgConnection;
    use std::sync::{
        Arc,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    };
    type Error = PgTransactionError<BusinessError>;

    #[derive(Clone)]
    struct Bridge {
        deletes: Arc<AtomicUsize>,
        fail_seal: Arc<AtomicBool>,
    }
    impl PgLegalDestructionBridge for Bridge {
        async fn prepare(&mut self, _: &mut PgConnection, _: &str, _: &str) -> Result<(), Error> {
            Ok(())
        }
        async fn assert_current(
            &mut self,
            _: &mut PgConnection,
            _: &str,
            _: &str,
        ) -> Result<(), Error> {
            Ok(())
        }
        async fn locked_source(
            &mut self,
            _: &mut PgConnection,
            _: &str,
            _: &str,
            _: &str,
        ) -> Result<Option<LockedDestructionSource>, Error> {
            unreachable!("empty manifest")
        }
        async fn link_current(
            &mut self,
            _: &mut PgConnection,
            _: &str,
            _: &str,
            _: &str,
            _: &str,
        ) -> Result<bool, Error> {
            unreachable!("empty manifest")
        }
        async fn source_shared(
            &mut self,
            _: &mut PgConnection,
            _: &str,
            _: &str,
            _: &str,
        ) -> Result<bool, Error> {
            unreachable!("empty manifest")
        }
        async fn retained_ledger(
            &mut self,
            _: &mut PgConnection,
            _: &str,
        ) -> Result<Vec<DestructionLedgerEntry>, Error> {
            unreachable!("empty manifest")
        }
        async fn object_shared(
            &mut self,
            _: &mut PgConnection,
            _: &str,
            _: &str,
        ) -> Result<bool, Error> {
            unreachable!("empty manifest")
        }
        async fn destroy(
            &mut self,
            _: &mut PgConnection,
            _: &str,
            _: &str,
            _: &LegalDestructionManifest,
        ) -> Result<(), Error> {
            self.deletes.fetch_add(1, Ordering::SeqCst);
            Ok(())
        }
        async fn retire_source(
            &mut self,
            c: &mut PgConnection,
            company: &str,
            source: &str,
            now: i64,
        ) -> Result<(), Error> {
            sqlx::query(
                "UPDATE attachments SET source_state='destroyed',destroyed_at=$1 WHERE id=$2 AND company_id=$3 AND source_state='available' AND legal_hold=0",
            )
            .bind(now)
            .bind(source)
            .bind(company)
            .execute(&mut *c)
            .await?;
            Ok(())
        }
        async fn retire_ledger(
            &mut self,
            c: &mut PgConnection,
            _: &str,
            source: &str,
            now: i64,
        ) -> Result<(), Error> {
            sqlx::query(
                "UPDATE attachment_storage_ledger SET state='destroyed',destroyed_at=$1 WHERE attachment_id=$2 AND state='stored'",
            )
            .bind(now)
            .bind(source)
            .execute(&mut *c)
            .await?;
            Ok(())
        }
        async fn record_retirement(
            &mut self,
            c: &mut PgConnection,
            req: RetirementRecord<'_>,
        ) -> Result<(), Error> {
            let RetirementRecord {
                company,
                source,
                action,
                event_id,
                details,
                now,
            } = req;
            sqlx::query(
                "INSERT INTO attachment_events(id,company_id,attachment_id,actor_id,action,details_json,created_at) VALUES($1,$2,$3,'system:legal',$4,$5::jsonb,$6) ON CONFLICT(id) DO NOTHING",
            )
            .bind(event_id)
            .bind(company)
            .bind(source)
            .bind(action)
            .bind(details)
            .bind(now)
            .execute(&mut *c)
            .await?;
            Ok(())
        }
        async fn seal(
            &mut self,
            c: &mut PgConnection,
            company: &str,
            destruction: &str,
            manifest: &LegalDestructionManifest,
            now: i64,
        ) -> Result<(), Error> {
            // Failure injection precedes any write (empty-manifest retry
            // oracle); otherwise drive the primitives in application-seal
            // order: retire source, retire ledger, then both events.
            if self.fail_seal.load(Ordering::SeqCst) {
                return Err(PersistenceError::new("TEST_FAILURE_AFTER_BYTES").into());
            }
            for source in &manifest.canonical_sources {
                self.retire_source(c, company, &source.id, now).await?;
                self.retire_ledger(c, company, &source.id, now).await?;
                for action in ["source.destroyed", "source.bytes_deleted"] {
                    self.record_retirement(
                        c,
                        RetirementRecord {
                            company,
                            source: &source.id,
                            action,
                            event_id: &format!(
                                "legal-destruction-{destruction}-{}-{action}",
                                source.id
                            ),
                            details: &serde_json::json!({"destructionId": destruction, "checksum": source.checksum})
                                .to_string(),
                            now,
                        },
                    )
                    .await?;
                }
            }
            Ok(())
        }
    }

    impl PgLegalDestructionManifestBridge for Bridge {
        async fn prepare_manifest(
            &mut self,
            _: &mut PgConnection,
            _: &str,
            _: &str,
        ) -> Result<(), Error> {
            Ok(())
        }
        async fn canonical_source(
            &mut self,
            _: &mut PgConnection,
            _: &str,
            _: &str,
            _: &str,
        ) -> Result<Option<CurrentDestructionSource>, Error> {
            unreachable!("legacy-only test")
        }
        async fn stored_ledger(
            &mut self,
            _: &mut PgConnection,
            _: &str,
        ) -> Result<Vec<DestructionLedgerEntry>, Error> {
            unreachable!("legacy-only test")
        }
    }

    async fn setup(pool: &DatabasePool) {
        let root =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../migrations/postgres");
        let migrations = load_migrations(root, MigrationTrack::HoldingWrite)
            .await
            .unwrap();
        migrate_database(pool, MigrationTrack::HoldingWrite, &migrations)
            .await
            .unwrap();
        sqlx::raw_sql("INSERT INTO organization_nodes(id,kind,slug,display_name,parent_id,company_id,branch_id,status) VALUES('company-a','company','company-a','Company A',NULL,'company-a',NULL,'active');
            INSERT INTO legal_items(id,company_id,kind,title,description,classification,country,jurisdiction,language,currency,timezone,priority,owner_id,created_by,state,version,created_at,updated_at) VALUES('item-a','company-a','matter','Archived','','internal','TH','TH','en','THB','Asia/Bangkok','normal','requester','requester','archived',1,1,1);
            INSERT INTO legal_retention_policies(id,company_id,name,days,basis,state,created_by,approved_by,version,created_at) VALUES('policy-a','company-a','Policy',1,'Retention','approved','requester','reviewer',1,1);
            INSERT INTO legal_retention_assignments(item_id,policy_id,policy_version,eligible_at,assigned_by,created_at) VALUES('item-a','policy-a',1,1,'requester',1);
            INSERT INTO legal_destructions(id,item_id,policy_id,policy_version,requested_by,approved_by,state,reason,manifest,created_at,approved_at) VALUES('destruction-a','item-a','policy-a',1,'requester','reviewer','approved','expired','{\"documents\":[],\"uploads\":[],\"keys\":[],\"canonicalSources\":[]}',1,2)")
            .execute(pool.raw()).await.unwrap();
    }

    /// Queue the distinct reviewer authority the native two-phase path
    /// revalidates, using the same byte-identical source image the TS
    /// producer hashed. The approver is seeded as `reviewer`, never the
    /// original requester, so the independent-review gate admits it.
    async fn seed_independent_reviewer(pool: &DatabasePool) {
        use sha2::{Digest, Sha256};
        let image: String = sqlx::query_scalar("SELECT jsonb_build_object('request',x.id,'item',i.id,'company',i.company_id,'branch',i.branch_id,'department',i.department_id,'kind',i.kind,'classification',i.classification,'state',i.state,'version',i.version,'requester',x.requested_by,'approver',x.approved_by,'manifest',x.manifest,'policyId',x.policy_id,'policyVersion',x.policy_version,'policy',to_jsonb(p))::text FROM legal_destructions x JOIN legal_items i ON i.id=x.item_id JOIN legal_retention_policies p ON p.id=x.policy_id AND p.company_id=i.company_id WHERE x.id='destruction-a'")
            .fetch_one(pool.raw()).await.unwrap();
        let hash = format!("{:x}", Sha256::digest(image.as_bytes()));
        let reviewer = serde_json::json!({"holdingId":"holding-a","companyId":"company-a","userId":"reviewer","assignmentId":"assignment-a","role":"manager","scope":{"kind":"holding"}}).to_string();
        sqlx::query("INSERT INTO legal_retention_execution_authorizations(command_id,destruction_id,item_id,company_id,kind,actor_id,assignment_id,authority_json,source_hash,item_version,created_at) VALUES('independent-resume','destruction-a','item-a','company-a','approve','reviewer','assignment-a',$1,$2,1,20)")
            .bind(reviewer).bind(hash).execute(pool.raw()).await.unwrap();
    }

    #[tokio::test]
    async fn queued_authority_reads_legacy_snapshot_and_rejects_source_or_transaction_drift() {
        use sha2::{Digest, Sha256};
        fixture::with_database(2, |pool| async move {
            setup(&pool).await;
            // Exact source image used by the existing TypeScript producer;
            // hash it independently in Rust rather than using the port's SQL.
            let image: String = sqlx::query_scalar("SELECT jsonb_build_object('request',x.id,'item',i.id,'company',i.company_id,'branch',i.branch_id,'department',i.department_id,'kind',i.kind,'classification',i.classification,'state',i.state,'version',i.version,'requester',x.requested_by,'approver',x.approved_by,'manifest',x.manifest,'policyId',x.policy_id,'policyVersion',x.policy_version,'policy',to_jsonb(p))::text FROM legal_destructions x JOIN legal_items i ON i.id=x.item_id JOIN legal_retention_policies p ON p.id=x.policy_id AND p.company_id=i.company_id WHERE x.id='destruction-a'")
                .fetch_one(pool.raw()).await.unwrap();
            let hash = format!("{:x}", Sha256::digest(image.as_bytes()));
            let legacy = serde_json::json!({"holdingId":"holding-a","companyId":"company-a","userId":"reviewer","assignmentId":"assignment-a","role":"manager","scope":{"kind":"holding"},"iam":{"permissions":["legal.destroy"]}}).to_string();
            sqlx::query("INSERT INTO legal_retention_execution_authorizations(command_id,destruction_id,item_id,company_id,kind,actor_id,assignment_id,authority_json,source_hash,item_version,created_at) VALUES('approve-key','destruction-a','item-a','company-a','approve','reviewer','assignment-a',$1,$2,1,10)")
                .bind(legacy).bind(hash).execute(pool.raw()).await.unwrap();
            let mut owner = pool.raw().begin().await.unwrap();
            sqlx::query("SET TRANSACTION ISOLATION LEVEL SERIALIZABLE").execute(&mut *owner).await.unwrap();
            let witness = read_legal_queued_authority(&mut owner, "company-a", "destruction-a").await.unwrap();
            assert!(matches!(witness.identity().unwrap(), LegalQueuedIdentity::LegacyWorkContext(_)));
            assert_eq!((witness.actor_id(), witness.assignment_id()), ("reviewer", "assignment-a"));
            witness.require_current(&mut owner).await.unwrap();
            let mut other = pool.raw().begin().await.unwrap();
            sqlx::query("SET TRANSACTION ISOLATION LEVEL SERIALIZABLE").execute(&mut *other).await.unwrap();
            assert!(witness.require_current(&mut other).await.is_err());
            other.rollback().await.unwrap();
            sqlx::query("UPDATE legal_items SET version=version+1 WHERE id='item-a'").execute(&mut *owner).await.unwrap();
            assert!(witness.require_current(&mut owner).await.is_err());
            owner.rollback().await.unwrap();
            assert!(read_legal_queued_authority(&mut *pool.raw().acquire().await.unwrap(), "company-a", "destruction-a").await.is_err(), "caller must hold a transaction");
        }).await;
    }

    #[tokio::test]
    async fn snapshot_includes_actual_documents_and_external_uploads() {
        fixture::with_database(2, |pool| async move {
            setup(&pool).await;
            sqlx::raw_sql("INSERT INTO legal_documents(id,item_id,version,name,media_type,checksum,bytes,body,object_key,locked,created_by,created_at) VALUES('doc-a','item-a',1,'doc','text/plain','document-hash',3,'abc','legal/company-a/item-a/doc',false,'requester',1);
                INSERT INTO legal_shares(id,item_id,document_id,email,expires_at,created_by,created_at) VALUES('share-a','item-a','doc-a','user@example.test',9999999999999,'requester',1);
                INSERT INTO legal_external_uploads(id,share_id,object_key,checksum,name,media_type,bytes,created_by,created_at) VALUES('upload-a','share-a','legal/company-a/item-a/upload','upload-hash','upload','text/plain',3,'guest',1)")
                .execute(pool.raw()).await.unwrap();
            let bridge = Bridge { deletes: Arc::new(AtomicUsize::new(0)), fail_seal: Arc::new(AtomicBool::new(false)) };
            let unit = PgUnitOfWork::new(pool.clone());
            let first_bridge = bridge.clone();
            let manifest = unit.run_once(TransactionOptions::default(), move |c| Box::pin(async move {
                let prepared = prepare_legal_destruction_manifest(c, &mut first_bridge.clone(), "company-a", "item-a").await?;
                let mut retention = PgLegalRetention::with_prepared_manifest(c, prepared);
                let wrong = retention.manifest("other-item", "company-a", 10).await.unwrap_err();
                assert!(matches!(wrong, PgTransactionError::Business(ref error) if error.code == "LEGAL_DESTRUCTION_MANIFEST_CHANGED"));
                retention.manifest("item-a", "company-a", 10).await
            })).await.unwrap();
            assert_eq!(manifest["documents"][0]["id"], "doc-a");
            assert_eq!(manifest["uploads"][0]["id"], "upload-a");
            assert_eq!(manifest["keys"], serde_json::json!(["legal/company-a/item-a/doc", "legal/company-a/item-a/upload"]));
            assert_eq!(manifest["canonicalSources"], serde_json::json!([]));
            let stale = unit.run_once(TransactionOptions::default(), move |c| Box::pin(async move {
                prepare_legal_destruction_manifest(c, &mut bridge.clone(), "company-a", "item-a").await
            })).await.unwrap();
            unit.run_once(TransactionOptions::default(), move |c| Box::pin(async move {
                let mut retention = PgLegalRetention::with_prepared_manifest(c, stale);
                let error = retention.manifest("item-a", "company-a", 10).await.unwrap_err();
                assert!(matches!(error, PgTransactionError::Business(ref error) if error.code == "LEGAL_DESTRUCTION_MANIFEST_CHANGED"));
                Ok::<_, Error>(())
            })).await.unwrap();
        }).await;
    }

    #[tokio::test]
    async fn committed_journal_survives_failure_after_byte_effect_and_retry_completes() {
        fixture::with_database(2, |pool| async move {
            setup(&pool).await;
            let deletes = Arc::new(AtomicUsize::new(0));
            let failure = Arc::new(AtomicBool::new(true));
            let bridge = Bridge { deletes: deletes.clone(), fail_seal: failure.clone() };
            let unit = PgUnitOfWork::new(pool.clone());
            let first = bridge.clone();
            let outcome = unit.run_once(TransactionOptions::default(), move |c| Box::pin(async move {
                let mut bridge = first;
                let journal = journal_legal_destruction(c, &mut bridge, "company-a", "destruction-a", "start-a", 10).await?;
                assert_eq!(journal, LegalDestructionJournal::Started);
                let error = execute_legal_destruction(c, &mut bridge, "company-a", "destruction-a", "end-invalid", 11).await.unwrap_err();
                assert!(matches!(error, PgTransactionError::Business(ref error) if error.code == "LEGAL_DESTRUCTION_JOURNAL_NOT_COMMITTED"));
                Ok::<_, Error>(())
            })).await;
            assert!(outcome.is_ok());
            assert_eq!(deletes.load(Ordering::SeqCst), 0);
            let second = bridge.clone();
            let failed = unit.run_once(TransactionOptions::default(), move |c| Box::pin(async move {
                execute_legal_destruction(c, &mut second.clone(), "company-a", "destruction-a", "end-failed", 12).await
            })).await;
            assert!(failed.is_err());
            assert_eq!(deletes.load(Ordering::SeqCst), 1);
            let state: String = sqlx::query_scalar("SELECT state FROM legal_destructions WHERE id='destruction-a'").fetch_one(pool.raw()).await.unwrap();
            assert_eq!(state, "executing");
            let events: i64 = sqlx::query_scalar("SELECT count(*) FROM legal_events WHERE item_id='item-a' AND action='retention.started'").fetch_one(pool.raw()).await.unwrap();
            assert_eq!(events, 1);
            failure.store(false, Ordering::SeqCst);
            let result = unit.run_once(TransactionOptions::default(), move |c| Box::pin(async move {
                execute_legal_destruction(c, &mut bridge.clone(), "company-a", "destruction-a", "end-ok", 13).await
            })).await.unwrap();
            assert!(result);
            let state: String = sqlx::query_scalar("SELECT state FROM legal_destructions WHERE id='destruction-a'").fetch_one(pool.raw()).await.unwrap();
            assert_eq!(state, "completed");
            assert_eq!(deletes.load(Ordering::SeqCst), 2);
        }).await;
    }

    struct Ids(u64);
    impl IdentifierSource for Ids {
        fn next(&mut self) -> RecordId {
            self.0 += 1;
            RecordId::new(format!("native-destruction-{}", self.0)).unwrap()
        }
    }

    #[tokio::test]
    async fn native_execute_with_sources_requires_independent_reviewer_and_same_unit() {
        use serde_json::json;
        use sha2::{Digest, Sha256};
        fixture::with_database(2, |pool| async move {
            setup(&pool).await;
            let image: String = sqlx::query_scalar("SELECT jsonb_build_object('request',x.id,'item',i.id,'company',i.company_id,'branch',i.branch_id,'department',i.department_id,'kind',i.kind,'classification',i.classification,'state',i.state,'version',i.version,'requester',x.requested_by,'approver',x.approved_by,'manifest',x.manifest,'policyId',x.policy_id,'policyVersion',x.policy_version,'policy',to_jsonb(p))::text FROM legal_destructions x JOIN legal_items i ON i.id=x.item_id JOIN legal_retention_policies p ON p.id=x.policy_id AND p.company_id=i.company_id WHERE x.id='destruction-a'")
                .fetch_one(pool.raw()).await.unwrap();
            let hash = format!("{:x}", Sha256::digest(image.as_bytes()));
            // A queued reviewer who is the original requester is refused by the
            // native iam_same_person parity gate before any owner phase starts.
            let same = json!({"holdingId":"holding-a","companyId":"company-a","userId":"requester","assignmentId":"assignment-a","role":"manager","scope":{"kind":"holding"}}).to_string();
            sqlx::query("INSERT INTO legal_retention_execution_authorizations(command_id,destruction_id,item_id,company_id,kind,actor_id,assignment_id,authority_json,source_hash,item_version,created_at) VALUES('same-person','destruction-a','item-a','company-a','approve','requester','assignment-a',$1,$2,1,10)")
                .bind(same).bind(&hash).execute(pool.raw()).await.unwrap();
            let mut control = pool.raw().begin().await.unwrap();
            sqlx::query("SET TRANSACTION ISOLATION LEVEL SERIALIZABLE").execute(&mut *control).await.unwrap();
            let denied = match LegalRetentionUnit::read(&mut control, "company-a", "destruction-a").await {
                Ok(_) => panic!("a reviewer who is the requester must be refused"),
                Err(error) => error,
            };
            assert!(matches!(denied, PgTransactionError::Business(ref error) if error.code == "LEGAL_INDEPENDENT_REVIEW"));
            control.rollback().await.unwrap();

            // A later, distinct queued reviewer is the current authority. The
            // native two-phase path journals, then deletes only after the unit
            // revalidates both authority and independent review at the byte gate.
            let reviewer = json!({"holdingId":"holding-a","companyId":"company-a","userId":"reviewer","assignmentId":"assignment-a","role":"manager","scope":{"kind":"holding"}}).to_string();
            sqlx::query("INSERT INTO legal_retention_execution_authorizations(command_id,destruction_id,item_id,company_id,kind,actor_id,assignment_id,authority_json,source_hash,item_version,created_at) VALUES('independent','destruction-a','item-a','company-a','approve','reviewer','assignment-a',$1,$2,1,20)")
                .bind(reviewer).bind(&hash).execute(pool.raw()).await.unwrap();
            let deletes = Arc::new(AtomicUsize::new(0));
            let bridge = Bridge { deletes: deletes.clone(), fail_seal: Arc::new(AtomicBool::new(false)) };
            let outcome = execute_with_sources(&pool, bridge, "company-a", "destruction-a", 10, &mut Ids(0)).await.unwrap();
            assert_eq!(outcome, LegalDestructionExecution::Completed);
            assert_eq!(deletes.load(Ordering::SeqCst), 1);
            let state: String = sqlx::query_scalar("SELECT state FROM legal_destructions WHERE id='destruction-a'").fetch_one(pool.raw()).await.unwrap();
            assert_eq!(state, "completed");
        }).await;
    }

    #[tokio::test]
    async fn hold_blocks_journal_and_execution_before_any_byte_deletion() {
        fixture::with_database(2, |pool| async move {
            setup(&pool).await;
            let deletes = Arc::new(AtomicUsize::new(0));
            let bridge = Bridge { deletes: deletes.clone(), fail_seal: Arc::new(AtomicBool::new(false)) };
            let unit = PgUnitOfWork::new(pool.clone());
            // A current hold makes the approved request ineligible: the journal
            // phase blocks it without a started event or any byte deletion.
            sqlx::raw_sql("INSERT INTO legal_holds(id,item_id,reason,state,created_by,created_at) VALUES('hold-a','item-a','oracle','active','requester',1);
                INSERT INTO legal_hold_targets(hold_id,item_id) VALUES('hold-a','item-a')")
                .execute(pool.raw()).await.unwrap();
            let held_bridge = bridge.clone();
            let journal = unit.run_once(TransactionOptions::default(), move |c| Box::pin(async move {
                let mut held_bridge = held_bridge;
                journal_legal_destruction(c, &mut held_bridge, "company-a", "destruction-a", "start-held", 10).await
            })).await.unwrap();
            assert_eq!(journal, LegalDestructionJournal::Blocked);
            assert_eq!(deletes.load(Ordering::SeqCst), 0);
            let row: (String, Option<String>) = sqlx::query_as("SELECT state,error FROM legal_destructions WHERE id='destruction-a'").fetch_one(pool.raw()).await.unwrap();
            assert_eq!(row, ("blocked".to_owned(), Some("HOLD_OR_RETENTION_POLICY_CHANGED".to_owned())));
            let events: i64 = sqlx::query_scalar("SELECT count(*) FROM legal_events WHERE item_id='item-a' AND action='retention.started'").fetch_one(pool.raw()).await.unwrap();
            assert_eq!(events, 0);
            // Release the hold, journal for real, then place a new hold before
            // execution: the execution phase refuses with LEGAL_HOLD and the
            // committed executing journal is left intact for review/retry.
            sqlx::query("UPDATE legal_holds SET state='released' WHERE id='hold-a'").execute(pool.raw()).await.unwrap();
            sqlx::query("UPDATE legal_destructions SET state='approved',error=NULL WHERE id='destruction-a'").execute(pool.raw()).await.unwrap();
            let journal_bridge = bridge.clone();
            let journal = unit.run_once(TransactionOptions::default(), move |c| Box::pin(async move {
                let mut journal_bridge = journal_bridge;
                journal_legal_destruction(c, &mut journal_bridge, "company-a", "destruction-a", "start-ok", 11).await
            })).await.unwrap();
            assert_eq!(journal, LegalDestructionJournal::Started);
            sqlx::raw_sql("INSERT INTO legal_holds(id,item_id,reason,state,created_by,created_at) VALUES('hold-b','item-a','oracle','active','requester',2);
                INSERT INTO legal_hold_targets(hold_id,item_id) VALUES('hold-b','item-a')")
                .execute(pool.raw()).await.unwrap();
            let exec_bridge = bridge.clone();
            let refused = unit.run_once(TransactionOptions::default(), move |c| Box::pin(async move {
                let mut exec_bridge = exec_bridge;
                execute_legal_destruction(c, &mut exec_bridge, "company-a", "destruction-a", "end-held", 12).await
            })).await.unwrap_err();
            assert!(matches!(refused, PgTransactionError::Business(ref error) if error.code == "LEGAL_HOLD"));
            assert_eq!(deletes.load(Ordering::SeqCst), 0);
            let state: String = sqlx::query_scalar("SELECT state FROM legal_destructions WHERE id='destruction-a'").fetch_one(pool.raw()).await.unwrap();
            assert_eq!(state, "executing");
        }).await;
    }

    #[tokio::test]
    async fn execute_with_sources_resumes_committed_journal_and_second_drain_is_no_candidate() {
        fixture::with_database(2, |pool| async move {
            setup(&pool).await;
            seed_independent_reviewer(&pool).await;
            // Simulate a prior drain whose journal committed (and then
            // crashed before/regardless of byte deletion): the row is left
            // `executing` with `started_at` set, so the journal phase must
            // report NoChange and the execution phase must resume it instead
            // of stopping as blocked (the retired TS driver's two-phase
            // shape). No extra `retention.started` event may be journaled.
            sqlx::query("UPDATE legal_destructions SET state='executing',started_at=3 WHERE id='destruction-a'")
                .execute(pool.raw()).await.unwrap();
            let deletes = Arc::new(AtomicUsize::new(0));
            let bridge = Bridge { deletes: deletes.clone(), fail_seal: Arc::new(AtomicBool::new(false)) };
            let outcome = execute_with_sources(&pool, bridge.clone(), "company-a", "destruction-a", 10, &mut Ids(0)).await.unwrap();
            assert_eq!(outcome, LegalDestructionExecution::Completed);
            assert_eq!(deletes.load(Ordering::SeqCst), 1);
            let state: String = sqlx::query_scalar("SELECT state FROM legal_destructions WHERE id='destruction-a'").fetch_one(pool.raw()).await.unwrap();
            assert_eq!(state, "completed");
            let started: i64 = sqlx::query_scalar("SELECT count(*) FROM legal_events WHERE item_id='item-a' AND action='retention.started'").fetch_one(pool.raw()).await.unwrap();
            assert_eq!(started, 0, "resume must not duplicate the journal event");
            let destroyed: i64 = sqlx::query_scalar("SELECT count(*) FROM legal_events WHERE item_id='item-a' AND action='retention.destroyed'").fetch_one(pool.raw()).await.unwrap();
            assert_eq!(destroyed, 1);
            // A second drain (the TS suites' repeat-drain assertion) finds a
            // completed row: NoCandidate, no byte re-deletion, no new event.
            let again = execute_with_sources(&pool, bridge, "company-a", "destruction-a", 11, &mut Ids(100)).await.unwrap();
            assert_eq!(again, LegalDestructionExecution::NoCandidate);
            assert_eq!(deletes.load(Ordering::SeqCst), 1);
        }).await;
    }

    #[tokio::test]
    async fn execute_with_sources_without_queued_authority_persists_review_and_deletes_nothing() {
        fixture::with_database(2, |pool| async move {
            setup(&pool).await;
            // No queued authorization row (the legacy-approval shape): the
            // same-unit authority read fails before any journal write. The
            // failure must still persist the durable review state in a
            // separate transaction — `failed` (no journal yet), attempts
            // incremented, error recorded — so the candidate leaves the
            // drain queue head instead of spinning in `approved`, and no
            // byte deletion is attempted. This mirrors the TS catch that
            // called `requireReview` around both phases.
            let deletes = Arc::new(AtomicUsize::new(0));
            let bridge = Bridge { deletes: deletes.clone(), fail_seal: Arc::new(AtomicBool::new(false)) };
            let error = execute_with_sources(&pool, bridge, "company-a", "destruction-a", 10, &mut Ids(0)).await.unwrap_err();
            assert!(matches!(error, PgTransactionError::Business(ref e) if e.code == "LEGAL_RETENTION_SOURCE_CHANGED"));
            assert_eq!(deletes.load(Ordering::SeqCst), 0);
            let row: (String, Option<String>, i32) = sqlx::query_as("SELECT state,error,attempts FROM legal_destructions WHERE id='destruction-a'").fetch_one(pool.raw()).await.unwrap();
            assert_eq!(row, ("failed".to_owned(), Some("DESTRUCTION_REQUIRES_REVIEW".to_owned()), 1));
        }).await;
    }

    #[tokio::test]
    async fn execute_with_sources_drains_on_single_connection_pool() {
        fixture::with_database(1, |pool| async move {
            setup(&pool).await;
            seed_independent_reviewer(&pool).await;
            // Resume shape on the smallest possible pool: the journal phase
            // must release its connection before the execution phase acquires
            // one, otherwise this drain stalls on the acquire timeout. The
            // composition mount pools two connections; one is the proof bound.
            sqlx::query("UPDATE legal_destructions SET state='executing',started_at=3 WHERE id='destruction-a'")
                .execute(pool.raw()).await.unwrap();
            let deletes = Arc::new(AtomicUsize::new(0));
            let bridge = Bridge { deletes: deletes.clone(), fail_seal: Arc::new(AtomicBool::new(false)) };
            let outcome = execute_with_sources(&pool, bridge.clone(), "company-a", "destruction-a", 10, &mut Ids(0)).await.unwrap();
            assert_eq!(outcome, LegalDestructionExecution::Completed);
            assert_eq!(deletes.load(Ordering::SeqCst), 1);
            let state: String = sqlx::query_scalar("SELECT state FROM legal_destructions WHERE id='destruction-a'").fetch_one(pool.raw()).await.unwrap();
            assert_eq!(state, "completed");
            let again = execute_with_sources(&pool, bridge, "company-a", "destruction-a", 11, &mut Ids(100)).await.unwrap();
            assert_eq!(again, LegalDestructionExecution::NoCandidate);
            assert_eq!(deletes.load(Ordering::SeqCst), 1);
        }).await;
    }

    #[tokio::test]
    async fn execute_with_sources_without_authority_persists_review_on_single_connection_pool() {
        fixture::with_database(1, |pool| async move {
            setup(&pool).await;
            // No queued authorization row: the journal phase fails, and the
            // review persistence that follows must not need a second
            // concurrent connection held hostage by the failed phase.
            let deletes = Arc::new(AtomicUsize::new(0));
            let bridge = Bridge { deletes: deletes.clone(), fail_seal: Arc::new(AtomicBool::new(false)) };
            let error = execute_with_sources(&pool, bridge, "company-a", "destruction-a", 10, &mut Ids(0)).await.unwrap_err();
            assert!(matches!(error, PgTransactionError::Business(ref e) if e.code == "LEGAL_RETENTION_SOURCE_CHANGED"));
            assert_eq!(deletes.load(Ordering::SeqCst), 0);
            let row: (String, Option<String>, i32) = sqlx::query_as("SELECT state,error,attempts FROM legal_destructions WHERE id='destruction-a'").fetch_one(pool.raw()).await.unwrap();
            assert_eq!(row, ("failed".to_owned(), Some("DESTRUCTION_REQUIRES_REVIEW".to_owned()), 1));
        }).await;
    }
}

/// The native `ai` read is the authoritative projection for the TypeScript
/// `legalAiHistory` adapter. Pin the exact seven-field projection that replaced
/// the deleted TS SELECT and every denial that must survive the cutover.
#[tokio::test]
async fn ai_history_matches_retired_select_and_enforces_authority() {
    fixture::with_database(2, |pool| async move {
        setup(&pool).await;
        seed(&pool).await;

        let history = read(
            &pool,
            ai_manager(),
            LegalAuxiliaryRead::ai_history("matter-open", ai_authority()),
        )
        .await
        .unwrap();
        let rows = history.as_array().unwrap();
        assert_eq!(rows.len(), 1, "one proposal for the current actor");
        assert_eq!(rows[0].as_object().unwrap().len(), 7);
        assert_eq!(rows[0]["id"], "ai-one");
        assert_eq!(rows[0]["source_version"], 1);
        assert_eq!(rows[0]["question"], "What applies?");
        assert_eq!(rows[0]["state"], "proposed");
        assert!(rows[0]["proposal"].is_null());
        assert!(rows[0]["error"].is_null());
        assert_eq!(rows[0]["created_at"], 1500);

        // The deleted TS SELECT was scoped by `created_by`; the native read
        // binds the current signed-in actor and hides another actor's rows.
        let other = read(
            &pool,
            actor("user-two", "legal_manager", &["legal.read", "legal.ai"]),
            LegalAuxiliaryRead::ai_history("matter-open", ai_authority()),
        )
        .await
        .unwrap();
        assert!(other.as_array().unwrap().is_empty());

        // A confidential item stays hidden from a non-member regardless of the
        // witness; `user-one` holds the seeded read membership.
        let hidden = read(
            &pool,
            actor("user-three", "legal_manager", &["legal.read", "legal.ai"]),
            LegalAuxiliaryRead::ai_history("contract-secret", ai_authority()),
        )
        .await
        .unwrap_err();
        assert_eq!(code(hidden), "NOT_FOUND");

        // legal.ai is required; legal.read alone cannot read AI history.
        let no_permission = read(
            &pool,
            actor("user-one", "legal_manager", &["legal.read"]),
            LegalAuxiliaryRead::ai_history("matter-open", ai_authority()),
        )
        .await
        .unwrap_err();
        assert_eq!(code(no_permission), "PERMISSION_REQUIRED");

        // A request path never carries purchase/readiness authority; the
        // owner derives the witness in its own transaction (enabled here, and
        // purchase admission unobserved outside enforced mode).
        let path = parse_auxiliary_path(&["ai".into(), "matter-open".into()], &[]).unwrap();
        let derived = read(&pool, ai_manager(), path.clone()).await.unwrap();
        assert_eq!(derived.as_array().unwrap().len(), 1);
        assert_eq!(derived[0]["id"], "ai-one");

        // Enforced mode derives purchase from the same unit: without a legal
        // grant or retained history right the path read is denied, an active
        // grant admits it, and inactivating the grant keeps the retained
        // history right audited by the grant event.
        let unpurchased_path = read_ai_mode(
            &pool,
            ai_manager(),
            path.clone(),
            AiHistoryPurchaseMode::Enforced,
        )
        .await
        .unwrap_err();
        assert_eq!(code(unpurchased_path), "PACKAGE_REQUIRED");
        let mut tx = pool.raw().begin().await.unwrap();
        sqlx::query("INSERT INTO company_package_grants(company_id,package_id,package_version,state,starts_at,ends_at,version,reason,evidence,updated_at) VALUES('company-a','legal',1,'active',0,NULL,1,'Synthetic reviewed purchase','public-synthetic-evidence',0)")
            .execute(&mut *tx)
            .await
            .unwrap();
        grant_event(&mut tx, None).await;
        tx.commit().await.unwrap();
        let granted = read_ai_mode(
            &pool,
            ai_manager(),
            path.clone(),
            AiHistoryPurchaseMode::Enforced,
        )
        .await
        .unwrap();
        assert_eq!(granted.as_array().unwrap().len(), 1);
        let mut tx = pool.raw().begin().await.unwrap();
        let before = grant_image(&mut tx).await;
        sqlx::query("UPDATE company_package_grants SET state='inactive',version=version+1 WHERE company_id='company-a' AND package_id='legal'")
            .execute(&mut *tx)
            .await
            .unwrap();
        grant_event(&mut tx, Some(before)).await;
        tx.commit().await.unwrap();
        let retained = read_ai_mode(
            &pool,
            ai_manager(),
            path,
            AiHistoryPurchaseMode::Enforced,
        )
        .await
        .unwrap();
        assert_eq!(retained.as_array().unwrap().len(), 1);

        let disabled_witness = read(
            &pool,
            ai_manager(),
            LegalAuxiliaryRead::ai_history(
                "matter-open",
                AiHistoryAuthority {
                    company_enabled: false,
                    item_purchased_history: true,
                },
            ),
        )
        .await
        .unwrap_err();
        assert_eq!(code(disabled_witness), "LEGAL_DISABLED");

        let unpurchased = read(
            &pool,
            ai_manager(),
            LegalAuxiliaryRead::ai_history(
                "matter-open",
                AiHistoryAuthority {
                    company_enabled: true,
                    item_purchased_history: false,
                },
            ),
        )
        .await
        .unwrap_err();
        assert_eq!(code(unpurchased), "PACKAGE_REQUIRED");

        // The owner re-checks the witness against its own settings in the same
        // unit: a stale/true witness cannot reopen a now-disabled Company.
        sqlx::query("UPDATE legal_settings SET enabled=false WHERE company_id='company-a'")
            .execute(pool.raw())
            .await
            .unwrap();
        let db_disabled = read(
            &pool,
            ai_manager(),
            LegalAuxiliaryRead::ai_history("matter-open", ai_authority()),
        )
        .await
        .unwrap_err();
        assert_eq!(code(db_disabled), "LEGAL_DISABLED");
        sqlx::query("UPDATE legal_settings SET enabled=true WHERE company_id='company-a'")
            .execute(pool.raw())
            .await
            .unwrap();
    })
    .await;
}

/// The catch-all slice reads: approval view, grouped features, register
/// export, evidence bundle, hold preview and executed copies, each behind
/// its retained permission and visibility scope.
#[tokio::test]
async fn catchall_reads_keep_permissions_scope_and_audits() {
    fixture::with_database(2, |pool| async move {
        setup(&pool).await;
        seed(&pool).await;
        sqlx::raw_sql(
            "INSERT INTO legal_case_events(id,item_id,category,title,owner_id,state,data,created_by,updated_by,updated_at) \
             VALUES('feature-one','matter-open','case_event','Hearing deed','user-one','planned','{\"eventType\":\"hearing\"}','user-one','user-one',1000); \
             INSERT INTO legal_links(source_id,target_id,relation) VALUES('matter-open','rule-law','evidence'); \
             INSERT INTO approval_instances(id,company_id,record_type,record_id,phase,cycle,requester_user_id,state,current_step,version,created_at,updated_at) \
             VALUES('approval-one','company-a','legal','matter-open','request',1,'user-one','pending',1,1,1000,1000); \
             INSERT INTO approval_steps(id,instance_id,ordinal,approver_user_id,authority,state) \
             VALUES('step-one','approval-one',1,'user-two','named','pending'); \
             INSERT INTO approval_decisions(id,instance_id,step_id,action,actor_user_id,reason,reviewed_version,command_id,created_at) \
             VALUES('decision-one','approval-one','step-one','approve','user-two','Reviewed',1,'command-one',1000); \
             INSERT INTO legal_approvals(item_id,cycle,document_id,document_hash,signers,reviewer_id,decision,created_at) \
             VALUES('matter-open',1,'doc-review','approvedhash','[]'::jsonb,'user-two','approved',1000); \
             INSERT INTO legal_executed_copies(id,item_id,document_id,approved_cycle,approved_document_id,approved_hash,executed_hash,metadata,state,imported_by,imported_at,version) \
             VALUES('copy-one','matter-open','doc-archive',1,'doc-review','approvedhash','executedhash','{\"signed\":true}','pending_review','user-two',1000,1); \
             INSERT INTO legal_executed_reviews(id,executed_copy_id,item_version,decision,checks,reason,reviewer_id,created_at) \
             VALUES('copy-review-one','copy-one',1,'changes_required','{\"contentMatches\":true}','Check pages','user-one',1001); \
             INSERT INTO legal_envelopes(id,item_id,document_id,document_hash,approved_version,state,consent,expires_at,created_by,created_at) \
             VALUES('envelope-one','matter-open','doc-review','approvedhash',1,'sent','recorded',2000,'user-one',1000); \
             INSERT INTO legal_signers(envelope_id,user_id,ordinal,state) VALUES('envelope-one','user-two',1,'pending');",
        )
        .execute(pool.raw())
        .await
        .unwrap();

        let export_actor = actor(
            "user-one",
            "legal_manager",
            &["legal.read", "legal.export", "legal.hold"],
        );

        // Features: groups follow the item kind; search filters count+rows.
        let features = read(
            &pool,
            manager(),
            LegalAuxiliaryRead::FeatureDetail {
                item_id: "matter-open".into(),
                category: None,
                page: None,
                search: String::new(),
            },
        )
        .await
        .unwrap();
        let categories: Vec<&str> = features
            .as_array()
            .unwrap()
            .iter()
            .map(|group| group["category"].as_str().unwrap())
            .collect();
        assert_eq!(categories, vec!["case_event", "schedule", "custody"]);
        assert_eq!(features[0]["total"], 1);
        assert_eq!(features[0]["rows"][0]["title"], "Hearing deed");
        assert_eq!(features[0]["rows"][0]["data"]["eventType"], "hearing");
        let filtered = read(
            &pool,
            manager(),
            LegalAuxiliaryRead::FeatureDetail {
                item_id: "matter-open".into(),
                category: Some("case_event".into()),
                page: Some("1".into()),
                search: "nomatch".into(),
            },
        )
        .await
        .unwrap();
        assert_eq!(filtered[0]["total"], 0);
        assert_eq!(filtered[0]["rows"].as_array().unwrap().len(), 0);

        // Register export: visible matter rows only, audited per row, and
        // the general read permission alone never admits it.
        let exported = read(
            &pool,
            export_actor.clone(),
            LegalAuxiliaryRead::RegisterExport {
                kind: "matter".into(),
            },
        )
        .await
        .unwrap();
        assert_eq!(exported.as_array().unwrap().len(), 3);
        assert_eq!(exported[0]["data"], json!({}));
        let audits: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM legal_access_events WHERE action='register.export'",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(audits, 3);
        let denied = read(
            &pool,
            manager(),
            LegalAuxiliaryRead::RegisterExport {
                kind: "matter".into(),
            },
        )
        .await
        .unwrap_err();
        assert_eq!(code(denied), "PERMISSION_REQUIRED");
        let bad_kind = read(
            &pool,
            export_actor.clone(),
            LegalAuxiliaryRead::RegisterExport {
                kind: "nope".into(),
            },
        )
        .await
        .unwrap_err();
        assert_eq!(code(bad_kind), "LEGAL_REQUEST_INVALID");

        // Evidence: full bundle under legal.export with its own audit row.
        let evidence = read(
            &pool,
            export_actor.clone(),
            LegalAuxiliaryRead::EvidenceBundle {
                item_id: "matter-open".into(),
            },
        )
        .await
        .unwrap();
        assert_eq!(evidence["recordId"], "matter-open");
        assert_eq!(evidence["exportedBy"], "user-one");
        assert_eq!(evidence["exportedAt"], "2026-11-10T17:00:00.000Z");
        assert_eq!(evidence["documents"].as_array().unwrap().len(), 1);
        assert_eq!(evidence["envelopes"][0]["signer_state"], "pending");
        assert_eq!(evidence["executedCopies"][0]["reviews"][0]["decision"], "changes_required");
        let evidence_audits: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM legal_access_events WHERE action='evidence.export'",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(evidence_audits, 1);

        // Hold preview follows evidence links inside the visible scope.
        let hold = read(
            &pool,
            export_actor.clone(),
            LegalAuxiliaryRead::HoldPreview {
                item_id: "matter-open".into(),
            },
        )
        .await
        .unwrap();
        let held: Vec<&str> = hold
            .as_array()
            .unwrap()
            .iter()
            .map(|row| row["id"].as_str().unwrap())
            .collect();
        assert!(held.contains(&"matter-open") && held.contains(&"rule-law"), "{held:?}");
        assert!(!held.contains(&"contract-secret"));

        // Approval view: current instance, steps and decision history.
        let approval = read(
            &pool,
            manager(),
            LegalAuxiliaryRead::Approval {
                item_id: "matter-open".into(),
            },
        )
        .await
        .unwrap();
        assert_eq!(approval["instance"]["id"], "approval-one");
        assert_eq!(approval["steps"].as_array().unwrap().len(), 1);
        assert_eq!(approval["history"][0]["action"], "approve");
        let no_approval = read(
            &pool,
            manager(),
            LegalAuxiliaryRead::Approval {
                item_id: "matter-archive".into(),
            },
        )
        .await
        .unwrap();
        assert_eq!(no_approval["instance"], Value::Null);
        assert_eq!(no_approval["steps"].as_array().unwrap().len(), 0);

        // Executed copies: parsed metadata/checks; confidential items stay
        // hidden from non-members even inside the same Company.
        let copies = read(
            &pool,
            manager(),
            LegalAuxiliaryRead::ExecutedCopies {
                item_id: "matter-open".into(),
            },
        )
        .await
        .unwrap();
        assert_eq!(copies.as_array().unwrap().len(), 1);
        assert_eq!(copies[0]["metadata"]["signed"], true);
        assert_eq!(copies[0]["reviews"][0]["checks"]["contentMatches"], true);
        assert_eq!(copies[0]["document_name"], "evidence.txt");
        let outsider = actor("user-two", "legal_manager", &["legal.read"]);
        let hidden = read(
            &pool,
            outsider,
            LegalAuxiliaryRead::ExecutedCopies {
                item_id: "contract-secret".into(),
            },
        )
        .await
        .unwrap_err();
        assert_eq!(code(hidden), "NOT_FOUND");
    })
    .await;
}

#[tokio::test]
async fn signing_decline_is_terminal_then_replacement_envelope_executes() {
    fixture::with_database(2, |pool| async move {
        setup(&pool).await;
        seed(&pool).await;
        sqlx::raw_sql(
            "INSERT INTO legal_approvals(item_id,cycle,document_id,document_hash,signers,reviewer_id,decision,created_at) \
             VALUES('matter-open',1,'doc-review','approvedhash','[]'::jsonb,'user-two','approved',1000); \
             INSERT INTO legal_executed_copies(id,item_id,document_id,approved_cycle,approved_document_id,approved_hash,executed_hash,metadata,state,imported_by,imported_at,version) \
             VALUES('copy-one','matter-open','doc-archive',1,'doc-review','approvedhash','executedhash','{\"signed\":true}','pending_review','user-two',1000,1); \
             INSERT INTO legal_executed_reviews(id,executed_copy_id,item_version,decision,checks,reason,reviewer_id,created_at) \
             VALUES('copy-review-one','copy-one',1,'changes_required','{\"contentMatches\":true}','Check pages','user-one',1001); \
             INSERT INTO legal_envelopes(id,item_id,document_id,document_hash,approved_version,state,consent,expires_at,created_by,created_at) \
             VALUES('envelope-one','matter-open','doc-review','approvedhash',1,'sent','recorded',2000,'user-one',1000); \
             INSERT INTO legal_signers(envelope_id,user_id,ordinal,state) VALUES('envelope-one','user-two',1,'pending'),('envelope-one','user-three',2,'pending');",
        )
        .execute(pool.raw())
        .await
        .unwrap();
        let signer = || actor("user-two", "legal_manager", &["legal.read"]);
        let checksum_before: String = sqlx::query_scalar("SELECT checksum FROM legal_documents WHERE id='doc-review'").fetch_one(pool.raw()).await.unwrap();
        assert_eq!(checksum_before.len(), 64);
        let decline_one = json!({
            "action": "signing.decline",
            "id": "matter-open",
            "expectedVersion": 1,
            "envelopeId": "envelope-one",
            "reason": "Terms do not match the approved draft"
        });
        let foreign = execute_signing(&pool, &manager(), &key("decline-foreign"), "decline-foreign-request", &decline_one, 1_500).await.unwrap_err();
        assert_eq!(code(foreign), "LEGAL_SIGNER");
        let declined = execute_signing(&pool, &signer(), &key("decline-one"), "decline-one-request", &decline_one, 1_500).await.unwrap();
        assert_eq!(declined["id"], "matter-open");
        assert_eq!(declined["version"], 2);
        let replayed = execute_signing(&pool, &signer(), &key("decline-one"), "decline-one-request", &decline_one, 1_500).await.unwrap();
        assert_eq!(replayed, declined);
        let envelope_state: String = sqlx::query_scalar("SELECT state FROM legal_envelopes WHERE id='envelope-one'").fetch_one(pool.raw()).await.unwrap();
        assert_eq!(envelope_state, "declined");
        let signer_state: String = sqlx::query_scalar("SELECT state FROM legal_signers WHERE envelope_id='envelope-one' AND user_id='user-two'").fetch_one(pool.raw()).await.unwrap();
        assert_eq!(signer_state, "declined");
        let remaining_state: String = sqlx::query_scalar("SELECT state FROM legal_signers WHERE envelope_id='envelope-one' AND user_id='user-three'").fetch_one(pool.raw()).await.unwrap();
        assert_eq!(remaining_state, "pending");
        let item_state: String = sqlx::query_scalar("SELECT state FROM legal_items WHERE id='matter-open'").fetch_one(pool.raw()).await.unwrap();
        assert_eq!(item_state, "open");
        let version: i64 = sqlx::query_scalar("SELECT version::bigint FROM legal_items WHERE id='matter-open'").fetch_one(pool.raw()).await.unwrap();
        assert_eq!(version, 2);
        let note: String = sqlx::query_scalar("SELECT note FROM legal_events WHERE item_id='matter-open' AND action='signing.decline'").fetch_one(pool.raw()).await.unwrap();
        assert_eq!(note, "Terms do not match the approved draft");
        let other = actor("user-three", "legal_manager", &["legal.read"]);
        let decline_other = json!({
            "action": "signing.decline",
            "id": "matter-open",
            "expectedVersion": 2,
            "envelopeId": "envelope-one",
            "reason": "Remaining signer rejects the same terms"
        });
        let terminal = execute_signing(&pool, &other, &key("decline-other"), "decline-other-request", &decline_other, 1_550).await.unwrap_err();
        assert_eq!(code(terminal), "LEGAL_ENVELOPE_STATE");
        let decline_repeat = json!({
            "action": "signing.decline",
            "id": "matter-open",
            "expectedVersion": 2,
            "envelopeId": "envelope-one",
            "reason": "Terms do not match the approved draft"
        });
        let repeat = execute_signing(&pool, &signer(), &key("decline-repeat"), "decline-repeat-request", &decline_repeat, 1_550).await.unwrap_err();
        assert_eq!(code(repeat), "LEGAL_ENVELOPE_STATE");
        let events: i64 = sqlx::query_scalar("SELECT count(*) FROM legal_events WHERE item_id='matter-open' AND action='signing.decline'").fetch_one(pool.raw()).await.unwrap();
        assert_eq!(events, 1);
        let receipts: i64 = sqlx::query_scalar("SELECT count(*) FROM command_receipts WHERE operation='legal.signing.decline'").fetch_one(pool.raw()).await.unwrap();
        assert_eq!(receipts, 1);
        sqlx::raw_sql(
            "INSERT INTO legal_envelopes(id,item_id,document_id,document_hash,approved_version,state,consent,expires_at,created_by,created_at) \
             VALUES('envelope-two','matter-open','doc-review','approvedhash',1,'sent','recorded',2000,'user-one',1600); \
             INSERT INTO legal_signers(envelope_id,user_id,ordinal,state) VALUES('envelope-two','user-two',1,'pending');",
        )
        .execute(pool.raw())
        .await
        .unwrap();
        let decline_two = json!({
            "action": "signing.decline",
            "id": "matter-open",
            "expectedVersion": 2,
            "envelopeId": "envelope-two",
            "reason": "Replacement terms superseded the draft"
        });
        let replaced = execute_signing(&pool, &signer(), &key("decline-two"), "decline-two-request", &decline_two, 1_700).await.unwrap();
        assert_eq!(replaced["version"], 3);
        let replacement_state: String = sqlx::query_scalar("SELECT state FROM legal_envelopes WHERE id='envelope-two'").fetch_one(pool.raw()).await.unwrap();
        assert_eq!(replacement_state, "declined");
        let replacement_signer: String = sqlx::query_scalar("SELECT state FROM legal_signers WHERE envelope_id='envelope-two' AND user_id='user-two'").fetch_one(pool.raw()).await.unwrap();
        assert_eq!(replacement_signer, "declined");
        let late_sign = json!({
            "action": "signing.sign",
            "id": "matter-open",
            "expectedVersion": 3,
            "envelopeId": "envelope-two"
        });
        let late = execute_signing(&pool, &signer(), &key("sign-late"), "sign-late-request", &late_sign, 1_750).await.unwrap_err();
        assert_eq!(code(late), "LEGAL_ENVELOPE_STATE");
        let document_hash: String = sqlx::query_scalar("SELECT document_hash FROM legal_envelopes WHERE id='envelope-two'").fetch_one(pool.raw()).await.unwrap();
        assert_eq!(document_hash, "approvedhash");
        let first_hash: String = sqlx::query_scalar("SELECT document_hash FROM legal_envelopes WHERE id='envelope-one'").fetch_one(pool.raw()).await.unwrap();
        assert_eq!(first_hash, "approvedhash");
        let checksum: String = sqlx::query_scalar("SELECT checksum FROM legal_documents WHERE id='doc-review'").fetch_one(pool.raw()).await.unwrap();
        assert_eq!(checksum, checksum_before);
        let final_version: i64 = sqlx::query_scalar("SELECT version::bigint FROM legal_items WHERE id='matter-open'").fetch_one(pool.raw()).await.unwrap();
        assert_eq!(final_version, 3);
        let final_events: i64 = sqlx::query_scalar("SELECT count(*) FROM legal_events WHERE item_id='matter-open' AND action='signing.decline'").fetch_one(pool.raw()).await.unwrap();
        assert_eq!(final_events, 2);
        let final_receipts: i64 = sqlx::query_scalar("SELECT count(*) FROM command_receipts WHERE operation='legal.signing.decline'").fetch_one(pool.raw()).await.unwrap();
        assert_eq!(final_receipts, 2);
        let copies = read(&pool, manager(), LegalAuxiliaryRead::ExecutedCopies { item_id: "matter-open".into() }).await.unwrap();
        assert_eq!(copies.as_array().unwrap().len(), 1);
        assert_eq!(copies[0]["approved_document_id"], "doc-review");
        assert_eq!(copies[0]["document_id"], "doc-archive");
        assert_eq!(copies[0]["approved_hash"], "approvedhash");
        assert_eq!(copies[0]["executed_hash"], "executedhash");
        assert_eq!(copies[0]["metadata"]["signed"], true);
        assert_eq!(copies[0]["reviews"][0]["decision"], "changes_required");
        let none = read(&pool, manager(), LegalAuxiliaryRead::ExecutedCopies { item_id: "matter-archive".into() }).await.unwrap();
        assert_eq!(none.as_array().unwrap().len(), 0);
        let hidden = read(&pool, signer(), LegalAuxiliaryRead::ExecutedCopies { item_id: "contract-secret".into() }).await.unwrap_err();
        assert_eq!(code(hidden), "NOT_FOUND");
    })
    .await;
}
