#[allow(
    dead_code,
    reason = "the actual Account/SSO fixture also serves account-owned lifecycle suites"
)]
#[path = "../../support/rust-account-queued-authority.rs"]
mod account_queue;
#[path = "../../support/rust-effective-authority.rs"]
mod auth;
#[allow(dead_code)]
#[path = "../../support/finance/review-composition.rs"]
mod citation_review;
use account_queue::account::database as fixture;
use auth::*;
use erpx_identity_access_server::public::effective_authority::{
    HoldingWorkAuthorizer, PgQueuedWorkAuthorizer, QueuedWorkBinding, WorkAuthorizationRequest,
};
use erpx_platform_composition::legal_queue_source::LegalQueuedSource;
use erpx_platform_runtime_server::public::postgres::{DatabasePool, PgTransactionError};
use erpx_platform_shared_server::public::{CompanyId, HoldingId, RecordId};
use std::sync::atomic::Ordering;
fn source() -> LegalQueuedSource {
    LegalQueuedSource::new(
        HoldingId::new("h001").unwrap(),
        CompanyId::new("company").unwrap(),
        RecordId::new("legal-job").unwrap(),
        RecordId::new("lease").unwrap(),
    )
}

#[tokio::test]
async fn native_account_family_signout_fences_both_holdings_during_compute_before_queued_retention()
{
    use erpx_platform_shared_server::public::Clock;
    use std::time::Duration;
    account_queue::account::with_system(|system|async move {
        let prepared=account_queue::prepare(system).await;
        let clock=prepared.system.scenario.clock.clone();let now=clock.now().get();
        let (holding,company)=prepared.authorizer.execute("acme.example.test",prepared.proof.clone(),prepared.selection.clone(),prepared.access.clone(),move|c,current|Box::pin(async move{
            sqlx::query("INSERT INTO legal_settings(company_id,enabled)VALUES($1,true)").bind(current.selection().workspace().company_id.as_str()).execute(&mut *c).await?;
            sqlx::query("INSERT INTO legal_items(id,company_id,kind,title,classification,country,jurisdiction,language,currency,timezone,priority,owner_id,created_by,created_at,updated_at)VALUES('retirement-item',$1,'contract','Synthetic','internal','TH','TH','en','THB','Asia/Bangkok','normal',$2,$2,0,0)").bind(current.selection().workspace().company_id.as_str()).bind(current.user_id().as_str()).execute(&mut *c).await?;
            sqlx::query("INSERT INTO legal_documents(id,item_id,version,name,media_type,checksum,bytes,body,created_by,created_at)VALUES('retirement-document','retirement-item',1,'synthetic.pdf','application/pdf',repeat('a',64),1,'x',$1,0)").bind(current.user_id().as_str()).execute(&mut *c).await?;
            sqlx::query("INSERT INTO legal_processing_jobs(id,company_id,item_id,document_id,checksum,kind,state,attempts,lease_token,lease_until,actor_json,created_by,created_at)VALUES('retirement-job',$1,'retirement-item','retirement-document',repeat('a',64),'verify','running',1,'retirement-lease',$2,$3,$4,0)").bind(current.selection().workspace().company_id.as_str()).bind(now+600_000).bind(QueuedWorkBinding::from_current(current).to_json()?).bind(current.user_id().as_str()).execute(c).await?;
            Ok((current.holding_id().clone(),current.selection().workspace().company_id.clone()))
        })).await.unwrap();
        let source=LegalQueuedSource::new(holding,company,RecordId::new("retirement-job").unwrap(),RecordId::new("retirement-lease").unwrap());
        // Prepared descriptors are data only. The original current transaction
        // has committed before the normal Account retirement command runs.
        let input=prepared.queued.execute(source.clone(),prepared.access.clone(),|_,_,owned|Box::pin(async move{Ok((owned.job().id.clone(),owned.job().document.checksum_sha256.clone()))})).await.unwrap();
        assert_eq!(input.0.as_str(),"retirement-job");
        tokio::time::timeout(Duration::from_secs(5),prepared.sign_out()).await.expect("compute retained an authority source lease").unwrap();
        for (pool,session) in prepared.system.holdings.iter().zip([&prepared.child_id,&prepared.second_holding_child_id]) {
            assert!(sqlx::query_scalar::<_,bool>("SELECT EXISTS(SELECT 1 FROM iam_revoked_sessions WHERE session_id=$1 AND user_id='fixture-a')").bind(session).fetch_one(pool.raw()).await.unwrap());
            assert_eq!(sqlx::query_scalar::<_,i64>("SELECT count(*)FROM active_work_contexts WHERE session_id=$1").bind(session).fetch_one(pool.raw()).await.unwrap(),0);
        }
        let finalization=prepared.queued.execute(source,prepared.access.clone(),|_,_,_|Box::pin(async{
            panic!("retired native Account family reached a current retention callback");
            #[allow(unreachable_code)]Ok(())
        })).await;
        assert!(matches!(finalization,Err(PgTransactionError::Business(_))));
        assert_eq!(sqlx::query_scalar::<_,i64>("SELECT count(*)FROM legal_document_inspections").fetch_one(prepared.system.holdings[0].raw()).await.unwrap(),0);
    }).await;
}
fn legal_access() -> WorkAuthorizationRequest {
    let mut request = auth::access();
    request.permission = "legal.read".into();
    request.module = Some("legal".into());
    request.destination = "legal/processing".into();
    request
}

#[tokio::test]
async fn citation_http_uses_actual_account_authority_and_retains_legal_sources() {
    use axum::{
        body::{Body, to_bytes},
        http::{Request, StatusCode},
    };
    use erpx_legal_server::public::auxiliary::{
        LegalAuxiliaryHttpService, LegalAuxiliaryHttpTarget,
    };
    use erpx_platform_composition::finance_journal_detail_http::FinanceJournalReadScopeHeaders;
    use erpx_platform_composition::legal::{LegalBackend, LegalConfiguration, LegalService};
    use std::sync::Arc;
    use tower::ServiceExt;

    citation_review::account::with_system(|system| async move {
        let p=citation_review::setup(system).await;
        let db=p.system.holdings[0].raw();
        sqlx::raw_sql("INSERT INTO iam_role_revisions(company_id,role_id,revision,permissions_json,grantable_json,scopes_json,created_by,created_at) VALUES('*','custom_finance_review',2,'[\"legal.read\",\"module.legal.read\"]','[]','[\"holding\"]','fixture',0); UPDATE iam_roles SET published_revision=2 WHERE company_id='*' AND id='custom_finance_review'; UPDATE assignments SET modules_json='[\"legal\"]' WHERE id IN ('finance-fixture-a','finance-fixture-b'); INSERT INTO legal_settings(company_id,enabled,ai_enabled) VALUES('company',true,true); INSERT INTO legal_items(id,company_id,kind,title,description,classification,country,jurisdiction,language,currency,timezone,priority,owner_id,created_by,state,version,created_at,updated_at) VALUES('citation-item','company','matter','Synthetic matter','','internal','TH','TH','en','THB','Asia/Bangkok','normal','fixture-a','fixture-a','open',1,0,0); INSERT INTO legal_documents(id,item_id,version,name,media_type,checksum,bytes,body,created_by,created_at) VALUES('citation-doc','citation-item',1,'source.txt','text/plain',repeat('a',64),9,'Test text','fixture-a',0)").execute(db).await.unwrap();
        let backend=Arc::new(LegalBackend::new(Arc::new(citation_review::account::fixture::account::policy()), Arc::new(FinanceJournalReadScopeHeaders), Arc::new(LegalService::new(p.authorizer.clone(), LegalConfiguration::new(HoldingId::new("h001").unwrap(),"acme".into(),CompanyId::new("company").unwrap()),p.system.scenario.clock.clone()))));
        let router=Arc::new(LegalAuxiliaryHttpService::new(vec![LegalAuxiliaryHttpTarget{host:"acme.example.test".into(),holding_slug:"acme".into(),origin:"https://acme.example.test".into(),backend}]).unwrap()).router();
        let request=|| Request::builder().uri("/api/v1/holdings/acme/legal/citations/citation-doc").header("host","acme.example.test").header("cookie",format!("__Host-erpx-product={}",p.maker_token.expose())).body(Body::empty()).unwrap();
        let response=router.clone().oneshot(request()).await.unwrap();
        assert_eq!(response.status(),StatusCode::OK);
        let actual:serde_json::Value=serde_json::from_slice(&to_bytes(response.into_body(),1_000_000).await.unwrap()).unwrap();
        // Independent TypeScript application oracle; its ports are read-only
        // fixture values and recordRead captures evidence without a TS writer.
        let script=r#"if(Bun.version!=='1.4.3')throw Error('PINNED_BUN_REQUIRED');const {createLegalCitationQuery}=await import('./modules/legal/server/src/application/citations.ts');const doc={id:'citation-doc',item_id:'citation-item',version:1,name:'source.txt',media_type:'text/plain',checksum:'a'.repeat(64),body:'Test text',object_key:null};const fn=createLegalCitationQuery({law:async()=>{throw Error()},chunk:async()=>null,document:async()=>doc,item:async()=>({id:'citation-item',title:'Synthetic matter',kind:'matter'}),available:async()=>true,recordRead:async()=>{},clock:{now:()=>1},identifiers:{next:()=> 'oracle'},error:(status,code,message)=>Object.assign(Error(message),{status,code})});process.stdout.write(JSON.stringify(await fn('citation-doc')));"#;
        let oracle=std::process::Command::new(std::env::var("ERPX_BUN_BIN").expect("pinned Bun required")).current_dir(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")).arg("-e").arg(script).output().unwrap();assert!(oracle.status.success(),"TS application oracle failed");
        let expected:serde_json::Value=serde_json::from_slice(&oracle.stdout).unwrap();assert_eq!(actual,expected);
        let audit:i64=sqlx::query_scalar("SELECT count(*) FROM legal_access_events WHERE item_id='citation-item' AND document_id='citation-doc' AND actor_id='fixture-a' AND action='document.citation.read'").fetch_one(db).await.unwrap();assert_eq!(audit,1);
        // Opaque citation IDs travel in the query, so the HTTP router cannot
        // reinterpret slash, dot segments, percent escapes or UTF-8 as paths.
        for (index,id) in [".","..","slash/a%2Fb",&"ก".repeat(80)].into_iter().enumerate() {
            sqlx::query("INSERT INTO legal_documents(id,item_id,version,name,media_type,checksum,bytes,body,created_by,created_at) VALUES($1,'citation-item',$2,'opaque.txt','text/plain',repeat('a',64),1,'x','fixture-a',0)").bind(id).bind((index+10) as i32).execute(db).await.unwrap();
            let query=url::form_urlencoded::Serializer::new(String::new()).append_pair("sourceId",id).finish();
            let request=Request::builder().uri(format!("/api/v1/holdings/acme/legal/citations?{query}")).header("host","acme.example.test").header("cookie",format!("__Host-erpx-product={}",p.maker_token.expose())).body(Body::empty()).unwrap();
            let response=router.clone().oneshot(request).await.unwrap();assert_eq!(response.status(),StatusCode::OK,"opaque ID {id:?}");
            let payload:serde_json::Value=serde_json::from_slice(&to_bytes(response.into_body(),1_000_000).await.unwrap()).unwrap();assert_eq!(payload["document_id"],id);
        }
        sqlx::raw_sql("INSERT INTO legal_items(id,company_id,kind,title,description,classification,country,jurisdiction,language,currency,timezone,priority,owner_id,created_by,state,version,created_at,updated_at) VALUES('citation-rule','company','rule','Law','','internal','TH','TH','en','THB','Asia/Bangkok','normal','fixture-a','fixture-a','active',1,0,0); INSERT INTO legal_rules(item_id,data) VALUES('citation-rule','{}'); INSERT INTO legal_documents(id,item_id,version,name,media_type,checksum,bytes,body,created_by,created_at) VALUES('citation-law-doc','citation-rule',1,'law.pdf','application/pdf',repeat('a',64),1,'','fixture-a',0); INSERT INTO legal_law_sources(id,company_id,rule_id,title,source_url,state,version,created_by,created_at) VALUES('citation-law-source','company','citation-rule','Law','https://law.example/law.pdf','active',1,'fixture-a',0); INSERT INTO legal_law_revisions(id,company_id,rule_id,source_id,document_id,document_checksum,revision_label,published_on,effective_from,extraction_method,state,version,created_by,created_at) VALUES('citation-law-revision','company','citation-rule','citation-law-source','citation-law-doc',repeat('a',64),'v1','2020-01-01','2020-01-01','manual','approved',1,'fixture-a',0); INSERT INTO legal_law_applicability(id,company_id,rule_id,revision_id,applies,basis,state,version,created_by,created_at) VALUES('citation-law-app','company','citation-rule','citation-law-revision',true,'fixture','approved',1,'fixture-a',0)").execute(db).await.unwrap();
        let boundary="x".repeat(196);
        for (id,text) in [(" x ","Space law"),("x","Plain law"),(boundary.as_str(),"Boundary law")] {
            sqlx::query("INSERT INTO legal_source_chunks(id,company_id,item_id,document_id,document_checksum,revision_id,text_review_id,page,page_mapping,section,text,text_checksum) VALUES($1,'company','citation-rule','citation-law-doc',repeat('a',64),'citation-law-revision',NULL,1,true,'1',$2,repeat('b',64))").bind(id).bind(text).execute(db).await.unwrap();
        }
        let law_request=|id:&str,date:&str| { let query=url::form_urlencoded::Serializer::new(String::new()).append_pair("sourceId",id).append_pair("asOf",date).finish();Request::builder().uri(format!("/api/v1/holdings/acme/legal/citations?{query}")).header("host","acme.example.test").header("cookie",format!("__Host-erpx-product={}",p.maker_token.expose())).body(Body::empty()).unwrap() };
        for (id,text) in [("law: x ","Space law"),("law:x","Plain law"),(&format!("law:{boundary}"),"Boundary law")] {
            let response=router.clone().oneshot(law_request(id,"2024-02-29")).await.unwrap();assert_eq!(response.status(),StatusCode::OK,"law ID {id:?}");
            let payload:serde_json::Value=serde_json::from_slice(&to_bytes(response.into_body(),1_000_000).await.unwrap()).unwrap();assert_eq!(payload["text"],text);
        }
        let before:i64=sqlx::query_scalar("SELECT count(*) FROM legal_access_events WHERE document_id='citation-law-doc'").fetch_one(db).await.unwrap();assert_eq!(before,3);
        for suffix in ["asOf=2024-02-29&asOf=2024-02-29", "asOf=&asOf=2024-02-29", "asOf=2024-02-29&asOf="] {
            let uri=format!("/api/v1/holdings/acme/legal/citations?sourceId=law%3Ax&{suffix}");
            let request=Request::builder().uri(uri).header("host","acme.example.test").header("cookie",format!("__Host-erpx-product={}",p.maker_token.expose())).body(Body::empty()).unwrap();
            assert_eq!(router.clone().oneshot(request).await.unwrap().status(),StatusCode::UNPROCESSABLE_ENTITY);
        }
        let other=Request::builder().uri("/api/v1/holdings/acme/legal/workspace?asOf=one&asOf=two").header("host","acme.example.test").header("cookie",format!("__Host-erpx-product={}",p.maker_token.expose())).body(Body::empty()).unwrap();
        assert_eq!(router.clone().oneshot(other).await.unwrap().status(),StatusCode::BAD_REQUEST);
        for suffix in ["asOf=2024-02-29&asOf=2024-02-29", "asOf=&asOf=2024-02-29", "asOf=2024-02-29&asOf="] {
            let uri=format!("/api/v1/holdings/acme/legal/citations?sourceId=.&{suffix}");
            let request=Request::builder().uri(uri).header("host","acme.example.test").header("cookie",format!("__Host-erpx-product={}",p.maker_token.expose())).body(Body::empty()).unwrap();
            let response=router.clone().oneshot(request).await.unwrap();assert_eq!(response.status(),StatusCode::OK);
            let payload:serde_json::Value=serde_json::from_slice(&to_bytes(response.into_body(),1_000_000).await.unwrap()).unwrap();assert_eq!(payload["document_id"],".");
        }
        for (id,date) in [("law:x",""),("law:x"," "),("law:x"," 2024-02-29 "),("law:x","2024-02-30"),(&format!("law:{}", "x".repeat(197)),"2024-02-29"),(&format!("law:{}", "x".repeat(197)),"")] {
            let response=router.clone().oneshot(law_request(id,date)).await.unwrap();assert_eq!(response.status(),StatusCode::UNPROCESSABLE_ENTITY);
            let payload:serde_json::Value=serde_json::from_slice(&to_bytes(response.into_body(),1_000_000).await.unwrap()).unwrap();assert_eq!(payload["error"]["code"],"LEGAL_CITATION_VALIDATION");
        }
        let unauthorized=Request::builder().uri("/api/v1/holdings/acme/legal/citations?sourceId=law%3Ax&asOf=").header("host","acme.example.test").body(Body::empty()).unwrap();
        let unauthorized=router.clone().oneshot(unauthorized).await.unwrap();assert_ne!(unauthorized.status(),StatusCode::UNPROCESSABLE_ENTITY);
        let after:i64=sqlx::query_scalar("SELECT count(*) FROM legal_access_events WHERE document_id='citation-law-doc'").fetch_one(db).await.unwrap();assert_eq!(after,before);
        let denied=Request::builder().uri("/api/v1/holdings/acme/legal/citations/citation-doc").header("host","acme.example.test").body(Body::empty()).unwrap();assert_ne!(router.clone().oneshot(denied).await.unwrap().status(),StatusCode::OK);
        // A real bound Files link is required when the reviewed document owns
        // an object. Revocation must deny the next read without another audit.
        sqlx::raw_sql("INSERT INTO upload_intents(id,owner_type,owner_id,purpose,original_name,media_type,declared_bytes,actual_bytes,checksum_sha256,staging_key,final_key,status,created_by,expires_at,created_at,updated_at) VALUES('citation-upload','legal','citation-item','legal_document','source.pdf','application/pdf',10,10,repeat('a',64),'citation-stage','citation-object','ready','fixture-a',9999999999999,0,0); INSERT INTO attachments(id,upload_id,owner_type,owner_id,purpose,object_key,revision,original_name,media_type,bytes,checksum_sha256,created_by,created_at,company_id,detected_media_type,source_state,scanned_at,scanner_definition_at) VALUES('citation-file','citation-upload','legal','citation-item','legal_document','citation-object',1,'source.pdf','application/pdf',10,repeat('a',64),'fixture-a',0,'company','application/pdf','available',0,0); INSERT INTO attachment_sets(id,company_id,target_type,target_id,component_kind,purpose_key,expected_target_version,policy_version,classification,audience_json,state,created_by,created_at,updated_at,bound_at,bound_command_id) VALUES('citation-set','company','legal_item','citation-item','record','legal_document',1,1,'internal','{}','bound','fixture-a',0,0,0,'citation-binding'); INSERT INTO attachment_links(id,set_id,attachment_id,state,created_by,created_at,expires_at,bound_at,binding_type,binding_id) VALUES('citation-link','citation-set','citation-file','bound','fixture-a',0,9999999999999,0,'legal_document','citation-object-doc'); INSERT INTO legal_documents(id,item_id,version,name,media_type,checksum,bytes,body,object_key,created_by,created_at,attachment_link_id,attachment_source_id) VALUES('citation-object-doc','citation-item',2,'source.pdf','application/pdf',repeat('a',64),10,'','citation-object','fixture-a',0,'citation-link','citation-file'); INSERT INTO legal_text_reviews(id,company_id,item_id,document_id,document_checksum,extraction_method,state,version,created_by,created_at) VALUES('citation-review','company','citation-item','citation-object-doc',repeat('a',64),'manual','approved',1,'fixture-a',0); INSERT INTO legal_source_chunks(id,company_id,item_id,document_id,document_checksum,revision_id,text_review_id,page,page_mapping,section,text,text_checksum) VALUES('citation-chunk','company','citation-item','citation-object-doc',repeat('a',64),NULL,'citation-review',1,true,'1','Retained reviewed passage',repeat('b',64))").execute(db).await.unwrap();
        let file_request=||Request::builder().uri("/api/v1/holdings/acme/legal/citations/document%3Acitation-chunk").header("host","acme.example.test").header("cookie",format!("__Host-erpx-product={}",p.maker_token.expose())).body(Body::empty()).unwrap();
        let file=router.clone().oneshot(file_request()).await.unwrap();assert_eq!(file.status(),StatusCode::OK);let payload:serde_json::Value=serde_json::from_slice(&to_bytes(file.into_body(),1_000_000).await.unwrap()).unwrap();assert_eq!((payload["document_id"].as_str(),payload["text"].as_str()),(Some("citation-object-doc"),Some("Retained reviewed passage")));
        sqlx::raw_sql("CREATE FUNCTION citation_files_drift() RETURNS trigger LANGUAGE plpgsql AS $$ BEGIN UPDATE attachments SET revoked_at=1 WHERE id='citation-file'; RETURN NEW; END $$; CREATE CONSTRAINT TRIGGER citation_files_drift AFTER INSERT ON legal_access_events DEFERRABLE INITIALLY DEFERRED FOR EACH ROW WHEN (NEW.document_id='citation-object-doc' AND NEW.action='document.citation.read') EXECUTE FUNCTION citation_files_drift()").execute(db).await.unwrap();
        let drift=router.clone().oneshot(file_request()).await.unwrap();assert_ne!(drift.status(),StatusCode::OK,"deferred Files drift must roll back");
        let (revoked,events):(Option<i64>,i64)=sqlx::query_as("SELECT revoked_at,(SELECT count(*) FROM legal_access_events WHERE document_id='citation-object-doc' AND action='document.citation.read') FROM attachments WHERE id='citation-file'").fetch_one(db).await.unwrap();assert_eq!((revoked,events),(None,1));
        sqlx::raw_sql("DROP TRIGGER citation_files_drift ON legal_access_events; DROP FUNCTION citation_files_drift()").execute(db).await.unwrap();
        sqlx::query("UPDATE attachments SET revoked_at=1 WHERE id='citation-file'").execute(db).await.unwrap();
        let revoked=router.clone().oneshot(file_request()).await.unwrap();assert_eq!(revoked.status(),StatusCode::NOT_FOUND);let error:serde_json::Value=serde_json::from_slice(&to_bytes(revoked.into_body(),1_000_000).await.unwrap()).unwrap();assert_eq!(error["error"]["code"],"LEGAL_CITATION_UNAVAILABLE");
        let file_audits:i64=sqlx::query_scalar("SELECT count(*) FROM legal_access_events WHERE document_id='citation-object-doc' AND action='document.citation.read'").fetch_one(db).await.unwrap();assert_eq!(file_audits,1);
        let extra_file_audits:i64=sqlx::query_scalar("SELECT count(*) FROM attachment_access_events WHERE attachment_id='citation-file'").fetch_one(db).await.unwrap();assert_eq!(extra_file_audits,0);
        // A deferred source mutation must be rejected after the audit, and the
        // owner transaction must roll back both the mutation and the audit.
        sqlx::raw_sql("CREATE FUNCTION citation_http_drift() RETURNS trigger LANGUAGE plpgsql AS $$ BEGIN UPDATE legal_items SET title='forged' WHERE id=NEW.item_id;RETURN NEW;END $$; CREATE CONSTRAINT TRIGGER citation_http_drift AFTER INSERT ON legal_access_events DEFERRABLE INITIALLY DEFERRED FOR EACH ROW WHEN (NEW.action='document.citation.read') EXECUTE FUNCTION citation_http_drift()").execute(db).await.unwrap();
        let response=router.clone().oneshot(request()).await.unwrap();assert_ne!(response.status(),StatusCode::OK,"late source mutation must roll back");
        let (title,count):(String,i64)=sqlx::query_as("SELECT title,(SELECT count(*) FROM legal_access_events WHERE document_id='citation-doc' AND action='document.citation.read') FROM legal_items WHERE id='citation-item'").fetch_one(db).await.unwrap();assert_eq!((title,count),("Synthetic matter".into(),1));
        sqlx::raw_sql("INSERT INTO legal_destructions(id,item_id,policy_id,policy_version,requested_by,state,reason,manifest,created_at) VALUES('citation-disposal','citation-item','policy',1,'fixture-a','requested','fixture','{}',0); INSERT INTO legal_disposals(document_id,destruction_id,checksum,disposed_at) VALUES('citation-doc','citation-disposal',repeat('a',64),1)").execute(db).await.unwrap();
        let gone=router.clone().oneshot(request()).await.unwrap();assert_eq!(gone.status(),StatusCode::GONE);let payload:serde_json::Value=serde_json::from_slice(&to_bytes(gone.into_body(),1_000_000).await.unwrap()).unwrap();assert_eq!(payload["error"]["code"],"LEGAL_DOCUMENT_DISPOSED");
        sqlx::raw_sql("INSERT INTO legal_items(id,company_id,kind,title,description,classification,country,jurisdiction,language,currency,timezone,priority,owner_id,created_by,state,version,created_at,updated_at) VALUES('citation-frozen-item','company','matter','Frozen','','internal','TH','TH','en','THB','Asia/Bangkok','normal','fixture-a','fixture-a','open',1,0,0); INSERT INTO legal_documents(id,item_id,version,name,media_type,checksum,bytes,body,created_by,created_at) VALUES('citation-frozen-doc','citation-frozen-item',1,'source.txt','text/plain',repeat('a',64),9,'Test text','fixture-a',0); INSERT INTO legal_destructions(id,item_id,policy_id,policy_version,requested_by,state,reason,manifest,created_at) VALUES('citation-frozen','citation-frozen-item','policy',1,'fixture-a','executing','fixture','{}',0)").execute(db).await.unwrap();
        let frozen=Request::builder().uri("/api/v1/holdings/acme/legal/citations/citation-frozen-doc").header("host","acme.example.test").header("cookie",format!("__Host-erpx-product={}",p.maker_token.expose())).body(Body::empty()).unwrap();let frozen=router.clone().oneshot(frozen).await.unwrap();assert_eq!(frozen.status(),StatusCode::CONFLICT);let payload:serde_json::Value=serde_json::from_slice(&to_bytes(frozen.into_body(),1_000_000).await.unwrap()).unwrap();assert_eq!(payload["error"]["code"],"LEGAL_RETENTION_FROZEN");
    }).await;
}
async fn seed_native_legal_job(authorizer: &HoldingWorkAuthorizer, pool: &DatabasePool) {
    use sha2::{Digest, Sha256};
    sqlx::raw_sql("INSERT INTO iam_role_revisions(company_id,role_id,revision,permissions_json,grantable_json,scopes_json,created_by,created_at) VALUES('*','custom_native_authority',2,'[\"finance.write\",\"module.finance.read\",\"legal.read\",\"module.legal.read\"]','[]','[\"holding\"]','fixture',0);UPDATE iam_roles SET published_revision=2 WHERE id='custom_native_authority'").execute(pool.raw()).await.unwrap();
    authorizer.execute("acme.example.test",proof(),input(),legal_access(),|connection,current|Box::pin(async move{
        sqlx::raw_sql("INSERT INTO legal_settings(company_id,enabled) VALUES('company',true);INSERT INTO legal_items(id,company_id,kind,title,classification,country,jurisdiction,language,currency,timezone,priority,owner_id,created_by,created_at,updated_at) VALUES('legal-item','company','contract','Synthetic','internal','TH','TH','en','THB','Asia/Bangkok','normal','user','user',0,0)").execute(&mut *connection).await?;
        let checksum=format!("{:x}",Sha256::digest(b"x"));
        sqlx::query("INSERT INTO legal_documents(id,item_id,version,name,media_type,checksum,bytes,body,created_by,created_at) VALUES('legal-document','legal-item',1,'synthetic.pdf','application/pdf',$1,1,'x','user',0)").bind(&checksum).execute(&mut *connection).await?;
        let snapshot=QueuedWorkBinding::from_current(current).to_json()?;
        sqlx::query("INSERT INTO legal_processing_jobs(id,company_id,item_id,document_id,checksum,kind,state,attempts,lease_token,lease_until,actor_json,created_by,created_at) VALUES('legal-job','company','legal-item','legal-document',$1,'verify','running',1,'lease',$2,$3,'user',0)").bind(checksum).bind(NOW+600_000).bind(snapshot).execute(connection).await?;Ok(())
    })).await.unwrap();
}
#[tokio::test]
async fn concrete_legal_owner_source_and_current_identity_are_both_required() {
    fixture::with_database(2, |control| async move {
        fixture::with_database(2, move |holding| async move {
            let (authorizer, clock) = setup(&control, &holding).await;
            seed_native_legal_job(authorizer.as_ref(), &holding).await;
            let queued = PgQueuedWorkAuthorizer::new(
                control.clone(),
                holding.clone(),
                HoldingId::new("h001").unwrap(),
                clock,
                holding_registry(),
            );
            queued
                .execute(source(), legal_access(), |connection, current, owned| {
                    Box::pin(async move {
                        assert_eq!(owned.job().id.as_str(), "legal-job");
                        assert!(current.has_permission("legal.read"));
                        assert_eq!(current.user_id(), owned.user_id());
                        sqlx::query("INSERT INTO native_owner_effects VALUES('actual-source')")
                            .execute(connection)
                            .await?;
                        Ok(())
                    })
                })
                .await
                .unwrap();
            let original: String = sqlx::query_scalar(
                "SELECT actor_json FROM legal_processing_jobs WHERE id='legal-job'",
            )
            .fetch_one(holding.raw())
            .await
            .unwrap();
            for (field, value) in [
                ("holdingId", serde_json::json!("foreign")),
                ("companyId", serde_json::json!("foreign")),
                ("userId", serde_json::json!("foreign")),
                ("role", serde_json::json!("holding_owner")),
                ("roleRevision", serde_json::json!(99)),
            ] {
                let mut forged: serde_json::Value = serde_json::from_str(&original).unwrap();
                forged[field] = value;
                sqlx::query("UPDATE legal_processing_jobs SET actor_json=$1 WHERE id='legal-job'")
                    .bind(forged.to_string())
                    .execute(holding.raw())
                    .await
                    .unwrap();
                let denied = queued
                    .execute(source(), legal_access(), |_, _, _| {
                        Box::pin(async {
                            panic!("foreign owner snapshot reached worker action");
                            #[allow(unreachable_code)]
                            Ok(())
                        })
                    })
                    .await;
                assert!(
                    matches!(denied, Err(PgTransactionError::Business(_))),
                    "forged {field} should deny before worker action"
                );
            }
            assert_eq!(
                sqlx::query_scalar::<_, i64>("SELECT count(*) FROM native_owner_effects")
                    .fetch_one(holding.raw())
                    .await
                    .unwrap(),
                1
            );
        })
        .await;
    })
    .await;
}
#[tokio::test]
async fn concrete_source_expiry_and_unstamped_completed_state_roll_back_cross_owner_effects() {
    fixture::with_database(2,|control|async move{fixture::with_database(2,move|holding|async move{
    let(authorizer,clock)=setup(&control,&holding).await;seed_native_legal_job(authorizer.as_ref(),&holding).await;
    let queued=PgQueuedWorkAuthorizer::new(control.clone(),holding.clone(),HoldingId::new("h001").unwrap(),clock.clone(),holding_registry());
    let advancing=clock.clone();let expired=queued.execute(source(),legal_access(),move|connection,_,_|{let clock=advancing.clone();Box::pin(async move{sqlx::query("INSERT INTO native_owner_effects VALUES('expired')").execute(connection).await?;clock.0.store(NOW+600_001,Ordering::SeqCst);Ok(())})}).await;assert!(matches!(expired,Err(PgTransactionError::Business(_))));clock.0.store(NOW,Ordering::SeqCst);
    let unstamped=queued.execute(source(),legal_access(),|connection,_,_|Box::pin(async move{sqlx::query("INSERT INTO native_owner_effects VALUES('unstamped')").execute(&mut *connection).await?;sqlx::query("UPDATE legal_processing_jobs SET state='completed',lease_token=NULL,lease_until=NULL WHERE id='legal-job'").execute(connection).await?;Ok(())})).await;assert!(matches!(unstamped,Err(PgTransactionError::Business(_))));
    assert_eq!(sqlx::query_scalar::<_,String>("SELECT state FROM legal_processing_jobs WHERE id='legal-job'").fetch_one(holding.raw()).await.unwrap(),"running");
    assert_eq!(sqlx::query_scalar::<_,i64>("SELECT count(*) FROM native_owner_effects").fetch_one(holding.raw()).await.unwrap(),0);
 }).await;}).await;
}

#[tokio::test]
async fn compute_between_short_transactions_retains_no_leases_and_rejects_current_role_or_control_binding_withdrawal()
 {
    use std::sync::Arc;
    use std::time::Duration;
    for withdrawal in ["role", "binding"] {
        fixture::with_database(2,move|control|async move{fixture::with_database(2,move|holding|async move{
        let(authorizer,clock)=setup(&control,&holding).await;seed_native_legal_job(authorizer.as_ref(),&holding).await;
        let queued=PgQueuedWorkAuthorizer::new(control.clone(),holding.clone(),HoldingId::new("h001").unwrap(),clock,holding_registry());
        // Prepared data is deliberately a job/input descriptor, not an opaque
        // owner witness, connection, authority context or previous file witness.
        let prepared=queued.execute(source(),legal_access(),|_,_,owned|Box::pin(async move{Ok((owned.job().id.clone(),owned.job().document.checksum_sha256.clone()))})).await.unwrap();
        let entered=Arc::new(tokio::sync::Notify::new());let release=Arc::new(tokio::sync::Notify::new());
        let compute={let entered=entered.clone();let release=release.clone();tokio::spawn(async move{entered.notify_one();release.notified().await;prepared})};
        tokio::time::timeout(Duration::from_secs(3),entered.notified()).await.unwrap();
        let writes=async {
            if withdrawal=="role" {
            sqlx::raw_sql("INSERT INTO iam_role_revisions(company_id,role_id,revision,permissions_json,grantable_json,scopes_json,created_by,created_at) VALUES('*','custom_native_authority',3,'[\"legal.read\",\"module.legal.read\"]','[]','[\"holding\"]','fixture',0);UPDATE iam_roles SET published_revision=3 WHERE id='custom_native_authority'").execute(holding.raw()).await.unwrap();
            } else {sqlx::query("UPDATE holding_bindings SET status='suspended'WHERE holding_id='h001'").execute(control.raw()).await.unwrap();}
            sqlx::query("UPDATE account_device_browsers SET revision=revision+1 WHERE id='browser'").execute(control.raw()).await.unwrap();
        };
        assert!(tokio::time::timeout(Duration::from_secs(3),writes).await.is_ok(),"a compute phase retained IAM or Control source locks");
        for pool in [&control,&holding]{assert!(!sqlx::query_scalar::<_,bool>("SELECT EXISTS(SELECT 1 FROM pg_stat_activity WHERE datname=current_database() AND pid<>pg_backend_pid() AND xact_start IS NOT NULL)").fetch_one(pool.raw()).await.unwrap(),"compute retained a database transaction");}
        release.notify_one();let computed=compute.await.unwrap();assert_eq!(computed.0.as_str(),"legal-job");
        let finalization=queued.execute(source(),legal_access(),|connection,_,_|Box::pin(async move{sqlx::query("INSERT INTO native_owner_effects VALUES('stale-computed-result')").execute(connection).await?;Ok(())})).await;
        assert!(matches!(finalization,Err(PgTransactionError::Business(_))),"a computed input descriptor became current authority");
        assert_eq!(sqlx::query_scalar::<_,i64>("SELECT count(*) FROM native_owner_effects").fetch_one(holding.raw()).await.unwrap(),0);
    }).await;}).await;
    }
}

#[cfg(feature = "legal-pdf-worker")]
mod split_worker {
    use super::*;
    use erpx_identity_access_server::public::effective_authority::AuthorizedWorkContext;
    use erpx_legal_server::public::*;
    use erpx_platform_composition::legal_pdf_worker::{
        LegalPdfBridgeFactory, run_legal_pdf_short_transactions,
    };
    use erpx_platform_runtime_server::public::postgres::PgTransactionError;
    use erpx_platform_shared_server::public::{
        BusinessError, CommandKey, FailureKind, IdentifierSource, TimestampMillis, UserId,
    };
    use sqlx::PgConnection;
    use std::sync::{Arc, atomic::AtomicUsize};
    type Error = PgTransactionError<BusinessError>;
    fn unused() -> Error {
        BusinessError::new(
            FailureKind::Unavailable,
            "EXPLICIT_SYNTHETIC_PORT",
            "This fixture does not configure this owner operation.",
        )
        .into()
    }
    // Explicit synthetic record/purchase ports test orchestration only. They do
    // not attest to a production record policy, purchase or signature result.
    #[derive(Clone)]
    struct FixtureFactory {
        next: Arc<AtomicUsize>,
    }
    struct FixtureBridge<'c> {
        current: &'c AuthorizedWorkContext,
    }
    struct FixtureIds(Arc<AtomicUsize>);
    impl IdentifierSource for FixtureIds {
        fn next(&mut self) -> RecordId {
            RecordId::new(format!(
                "composition-inspection-{}",
                self.0.fetch_add(1, Ordering::SeqCst)
            ))
            .unwrap()
        }
    }
    impl LegalPdfBridgeFactory for FixtureFactory {
        type Bridge<'c> = FixtureBridge<'c>;
        type Identifiers = FixtureIds;
        fn bridge<'c>(&'c self, current: &'c AuthorizedWorkContext) -> Self::Bridge<'c> {
            FixtureBridge { current }
        }
        fn identifiers(&self) -> FixtureIds {
            FixtureIds(self.next.clone())
        }
    }
    impl PgLegalProcessingBridge for FixtureBridge<'_> {
        async fn authorize_queue(
            &mut self,
            _: &mut PgConnection,
            _: &LegalProcessingActor,
            _: &CommandKey,
            _: &LegalProcessingDocument,
            _: LegalProcessingKind,
        ) -> Result<LegalProcessingQueueAuthority, Error> {
            Err(unused())
        }
        async fn replay(
            &mut self,
            _: &mut PgConnection,
            _: &LegalProcessingActor,
            _: &CommandKey,
            _: &RecordId,
            _: LegalProcessingKind,
        ) -> Result<Option<LegalProcessingReceipt>, Error> {
            Err(unused())
        }
        async fn record_queued(
            &mut self,
            _: &mut PgConnection,
            _: &LegalProcessingActor,
            _: &CommandKey,
            _: &LegalProcessingDocument,
            _: LegalProcessingKind,
            _: &LegalProcessingReceipt,
        ) -> Result<(), Error> {
            Err(unused())
        }
        async fn candidate_eligible(
            &mut self,
            _: &mut PgConnection,
            _: &LegalProcessingJob,
        ) -> Result<bool, Error> {
            Err(unused())
        }
        async fn authorize_status(
            &mut self,
            _: &mut PgConnection,
            _: &LegalProcessingActor,
            _: &RecordId,
        ) -> Result<(), Error> {
            Err(unused())
        }
        async fn authorize_completion(
            &mut self,
            _: &mut PgConnection,
            lease: &LegalProcessingLease,
        ) -> Result<(), Error> {
            self.current.require_permission("legal.read")?;
            if self.current.user_id() != &lease.job.created_by
                || self.current.selection().workspace().company_id != lease.job.company_id
            {
                return Err(unused());
            }
            Ok(())
        }
    }
    impl PgLegalPdfVerificationBridge for FixtureBridge<'_> {
        async fn authorize_document(
            &mut self,
            _: &mut PgConnection,
            job: &PdfVerificationJob,
            document: &LegalInspectionDocument,
        ) -> Result<String, Error> {
            self.current.require_permission("legal.read")?;
            if self.current.user_id() != &job.requested_by
                || self.current.selection().workspace().company_id != document.company_id
            {
                return Err(unused());
            }
            Ok(format!(
                "synthetic-current-role-{}",
                self.current.selection().role_revision()
            ))
        }
        async fn independent_person_review(
            &mut self,
            _: &mut PgConnection,
            _: &CompanyId,
            _: &UserId,
            _: &UserId,
        ) -> Result<bool, Error> {
            Err(unused())
        }
        async fn read_original(
            &mut self,
            _: &mut PgConnection,
            _: &PdfVerificationJob,
            _: &LegalInspectionDocument,
            _: usize,
        ) -> Result<LegalOriginalRead, Error> {
            Err(unused())
        }
        async fn revalidate_original(
            &mut self,
            _: &mut PgConnection,
            _: &PdfVerificationJob,
            _: &LegalInspectionDocument,
            _: &str,
        ) -> Result<(), Error> {
            Err(unused())
        }
    }
    struct ComputePort {
        holding: DatabasePool,
        control: DatabasePool,
        revoke_role: bool,
    }
    impl PdfVerifierProcess for ComputePort {
        async fn verify(
            &self,
            snapshot: AuthorizedPdfSnapshot,
            moment: TimestampMillis,
        ) -> Result<PdfVerificationEvidence, PdfVerificationFailure> {
            for pool in [&self.holding, &self.control] {
                assert!(!sqlx::query_scalar::<_,bool>("SELECT EXISTS(SELECT 1 FROM pg_stat_activity WHERE datname=current_database() AND pid<>pg_backend_pid() AND xact_start IS NOT NULL)").fetch_one(pool.raw()).await.unwrap(),"the concrete worker ran inside an owner transaction");
            }
            if self.revoke_role {
                tokio::time::timeout(std::time::Duration::from_secs(3),sqlx::raw_sql("INSERT INTO iam_role_revisions(company_id,role_id,revision,permissions_json,grantable_json,scopes_json,created_by,created_at) VALUES('*','custom_native_authority',3,'[\"legal.read\",\"module.legal.read\"]','[]','[\"holding\"]','fixture',0);UPDATE iam_roles SET published_revision=3 WHERE id='custom_native_authority'").execute(self.holding.raw())).await.unwrap().unwrap();
            }
            assert!(snapshot.trust.is_empty());
            Ok(PdfVerificationEvidence {
                snapshot: PdfVerificationSnapshotStamp {
                    document_checksum_sha256: snapshot.document_checksum_sha256,
                    authorization_revision: snapshot.authorization_revision,
                    trust_revision: snapshot.trust_revision,
                    trust: vec![],
                },
                inspection_id: None,
                computation: None,
                report: PdfValidationReport {
                    status: ValidationState::Indeterminate,
                    signatures: vec![],
                    reasons: vec!["SYNTHETIC_COMPOSITION_COMPUTE".into()],
                    validated_at: time::OffsetDateTime::from_unix_timestamp_nanos(
                        i128::from(moment.get()) * 1000000,
                    )
                    .unwrap()
                    .format(&time::format_description::well_known::Rfc3339)
                    .unwrap(),
                    trust_store_digest: "0".repeat(64),
                    mode: "offline-strict-revocation".into(),
                    engine: "Explicit synthetic composition fixture".into(),
                },
            })
        }
    }
    #[tokio::test]
    async fn concrete_pdf_runner_prepares_computes_and_retains_in_separate_current_units() {
        fixture::with_database(2, |control| async move {
            fixture::with_database(2, move |holding| async move {
                let (authorizer, clock) = setup(&control, &holding).await;
                seed_native_legal_job(authorizer.as_ref(), &holding).await;
                let queued = PgQueuedWorkAuthorizer::new(
                    control.clone(),
                    holding.clone(),
                    HoldingId::new("h001").unwrap(),
                    clock.clone(),
                    holding_registry(),
                );
                let result = run_legal_pdf_short_transactions(
                    &queued,
                    source(),
                    FixtureFactory {
                        next: Arc::new(AtomicUsize::new(0)),
                    },
                    &ComputePort {
                        holding: holding.clone(),
                        control,
                        revoke_role: false,
                    },
                    clock,
                )
                .await
                .unwrap();
                assert_eq!(result["status"], "indeterminate");
                assert_eq!(
                    sqlx::query_scalar::<_, String>(
                        "SELECT state FROM legal_processing_jobs WHERE id='legal-job'"
                    )
                    .fetch_one(holding.raw())
                    .await
                    .unwrap(),
                    "completed"
                );
                assert_eq!(
                    sqlx::query_scalar::<_, i64>("SELECT count(*) FROM legal_document_inspections")
                        .fetch_one(holding.raw())
                        .await
                        .unwrap(),
                    1
                );
            })
            .await;
        })
        .await;
    }
    #[tokio::test]
    async fn concrete_pdf_runner_cannot_retain_a_result_after_role_changes_during_compute() {
        fixture::with_database(2, |control| async move {
            fixture::with_database(2, move |holding| async move {
                let (authorizer, clock) = setup(&control, &holding).await;
                seed_native_legal_job(authorizer.as_ref(), &holding).await;
                let queued = PgQueuedWorkAuthorizer::new(
                    control.clone(),
                    holding.clone(),
                    HoldingId::new("h001").unwrap(),
                    clock.clone(),
                    holding_registry(),
                );
                let result = run_legal_pdf_short_transactions(
                    &queued,
                    source(),
                    FixtureFactory {
                        next: Arc::new(AtomicUsize::new(0)),
                    },
                    &ComputePort {
                        holding: holding.clone(),
                        control,
                        revoke_role: true,
                    },
                    clock,
                )
                .await;
                assert!(matches!(result, Err(PgTransactionError::Business(_))));
                assert_eq!(
                    sqlx::query_scalar::<_, i64>("SELECT count(*) FROM legal_document_inspections")
                        .fetch_one(holding.raw())
                        .await
                        .unwrap(),
                    0
                );
                assert_eq!(
                    sqlx::query_scalar::<_, String>(
                        "SELECT state FROM legal_processing_jobs WHERE id='legal-job'"
                    )
                    .fetch_one(holding.raw())
                    .await
                    .unwrap(),
                    "running"
                );
            })
            .await;
        })
        .await;
    }
}

#[cfg(feature = "legal-pdf-worker")]
mod actual_owners {
    use super::*;
    use erpx_commercial_server::public::purchases::current_package_catalogue;
    use erpx_files_server::public::canonical_original::LocalOriginalStore;
    use erpx_legal_server::public::record_policy::LegalCommercialMode;
    use erpx_legal_server::public::{
        AuthorizedPdfSnapshot, PdfVerificationEvidence, PdfVerificationFailure, PdfVerifierProcess,
    };
    use erpx_platform_administration_server::public::legal_release::current_legal_release_catalogue;
    use erpx_platform_composition::{
        legal_owner_policy::LegalOwnerConfiguration, legal_pdf_bridge::run_current_legal_pdf,
    };
    use erpx_platform_shared_server::public::TimestampMillis;
    use erpx_pms_server::public::scheduled_legal::ScheduledReleaseMode;
    use sha2::{Digest, Sha256};
    use std::{
        fs,
        sync::{Arc, atomic::AtomicUsize},
        time::Duration,
    };
    const KEY: &str = "legal/item/original.pdf";
    const BODY: &[u8] = b"%PDF-1.7\nSynthetic owner composition fixture\n%%EOF";
    async fn seed(authorizer: &HoldingWorkAuthorizer, pool: &DatabasePool) {
        sqlx::raw_sql("INSERT INTO iam_role_revisions(company_id,role_id,revision,permissions_json,grantable_json,scopes_json,created_by,created_at) VALUES('*','custom_native_authority',2,'[\"legal.read\",\"module.legal.read\"]','[]','[\"holding\"]','fixture',0);UPDATE iam_roles SET published_revision=2 WHERE id='custom_native_authority'").execute(pool.raw()).await.unwrap();
        authorizer.execute("acme.example.test",proof(),input(),legal_access(),|c,current|Box::pin(async move{
            sqlx::raw_sql("INSERT INTO legal_settings(company_id,enabled)VALUES('company',true);INSERT INTO legal_items(id,company_id,kind,title,classification,country,jurisdiction,language,currency,timezone,priority,owner_id,created_by,created_at,updated_at)VALUES('legal-item','company','contract','Synthetic','confidential','TH','TH','en','THB','Asia/Bangkok','normal','user','user',0,0);INSERT INTO legal_contracts VALUES('legal-item','{}');INSERT INTO legal_members VALUES('legal-item','user','read')").execute(&mut *c).await?;
            let hash=hex::encode(Sha256::digest(BODY));
            sqlx::query("INSERT INTO upload_intents(id,owner_type,owner_id,purpose,original_name,media_type,declared_bytes,actual_bytes,checksum_sha256,staging_key,final_key,status,created_by,expires_at,created_at,updated_at,company_id)VALUES('upload','legal_item','legal-item','legal_document','synthetic.pdf','application/pdf',$1,$1,$2,'staging/key',$3,'ready','user',$4,0,0,'company')").bind(BODY.len()as i64).bind(&hash).bind(KEY).bind(NOW+10000).execute(&mut *c).await?;
            sqlx::query("INSERT INTO attachments(id,upload_id,owner_type,owner_id,purpose,object_key,revision,original_name,media_type,bytes,checksum_sha256,created_by,created_at,company_id,source_state)VALUES('source','upload','legal_item','legal-item','legal_document',$1,1,'synthetic.pdf','application/pdf',$2,$3,'user',0,'company','quarantined')").bind(KEY).bind(BODY.len()as i64).bind(&hash).execute(&mut *c).await?;
            sqlx::raw_sql("UPDATE attachments SET source_state='scanning' WHERE id='source';UPDATE attachments SET source_state='available',detected_media_type='application/pdf',scanned_at=10,scanner_definition_at=9 WHERE id='source';INSERT INTO attachment_sets(id,company_id,target_type,target_id,component_kind,component_ref,purpose_key,expected_target_version,policy_version,classification,audience_json,retention_policy_key,state,created_by,created_at,updated_at,bound_at,bound_command_id)VALUES('set','company','legal_item','legal-item','record','command','legal_document',1,1,'restricted','{}','legal-managed','bound','user',0,0,1,'command');INSERT INTO attachment_links(id,set_id,attachment_id,upload_intent_id,state,created_by,created_at,expires_at,bound_at,binding_type,binding_id)VALUES('link','set','source','upload','bound','user',0,8000000000000000,1,'legal_document','legal-document');INSERT INTO attachment_scan_attempts(id,attachment_id,attempt,state,scanner_definition_at,created_at,completed_at)VALUES('scan','source',1,'clean',9,0,10)").execute(&mut *c).await?;
            sqlx::query("INSERT INTO legal_documents(id,item_id,version,name,media_type,checksum,bytes,object_key,created_by,created_at,attachment_link_id,attachment_source_id)VALUES('legal-document','legal-item',1,'synthetic.pdf','application/pdf',$1,$2,$3,'user',0,'link','source')").bind(&hash).bind(BODY.len()as i64).bind(KEY).execute(&mut *c).await?;
            sqlx::query("INSERT INTO legal_processing_jobs(id,company_id,item_id,document_id,checksum,kind,state,attempts,lease_token,lease_until,actor_json,created_by,created_at)VALUES('legal-job','company','legal-item','legal-document',$1,'verify','running',1,'lease',$2,$3,'user',0)").bind(hash).bind(NOW+600_000).bind(QueuedWorkBinding::from_current(current).to_json()?).execute(c).await?;Ok(())
        })).await.unwrap();
        let mut tx = pool.raw().begin().await.unwrap();
        sqlx::query("INSERT INTO company_package_grants(company_id,package_id,package_version,state,starts_at,ends_at,version,reason,evidence,updated_at)VALUES('company','legal',1,'active',0,$1,1,'Synthetic reviewed purchase','public-synthetic-evidence',0)").bind(NOW+3600000).execute(&mut *tx).await.unwrap();
        grant_event(&mut tx, None).await;
        tx.commit().await.unwrap();
    }
    async fn grant_image(c: &mut sqlx::PgConnection) -> serde_json::Value {
        sqlx::query_scalar("SELECT jsonb_build_object('companyId',company_id,'packageId',package_id,'packageVersion',package_version,'state',state,'startsAt',starts_at,'endsAt',ends_at,'version',version,'reason',reason,'evidence',evidence)FROM company_package_grants WHERE company_id='company'AND package_id='legal'").fetch_one(c).await.unwrap()
    }
    async fn grant_event(c: &mut sqlx::PgConnection, before: Option<serde_json::Value>) {
        let after = grant_image(c).await;
        sqlx::query("INSERT INTO company_package_grant_events(id,company_id,package_id,actor_id,request_hash,before_json,after_json,created_at)VALUES($1,'company','legal','synthetic-seed','public-synthetic-request',$2,$3,0)").bind(uuid::Uuid::new_v4().to_string()).bind(before).bind(after).execute(c).await.unwrap();
    }
    fn configuration() -> LegalOwnerConfiguration {
        LegalOwnerConfiguration {
            holding_id: HoldingId::new("h001").unwrap(),
            company_id: CompanyId::new("company").unwrap(),
            release_mode: ScheduledReleaseMode::Development,
            commercial_mode: LegalCommercialMode::Enforced,
            artifact_version: "unbuilt".into(),
            release_catalogue: Arc::new(current_legal_release_catalogue().unwrap()),
            purchase_catalogue: Arc::new(current_package_catalogue().unwrap()),
            engineering: None,
        }
    }
    fn store() -> (tempfile::TempDir, Arc<LocalOriginalStore>) {
        let root = tempfile::tempdir().unwrap();
        let directory = root.path().join(hex::encode(Sha256::digest(KEY)));
        fs::create_dir(&directory).unwrap();
        let version = uuid::Uuid::new_v4().to_string();
        fs::write(directory.join(&version), BODY).unwrap();
        fs::write(directory.join("current.json"),serde_json::to_vec(&serde_json::json!({"key":KEY,"version":version,"size":BODY.len(),"etag":hex::encode(Sha256::digest(BODY))})).unwrap()).unwrap();
        let store = Arc::new(LocalOriginalStore::open(root.path(), 1).unwrap());
        (root, store)
    }
    /// The only simulated effect is an unavailable verifier. Record policy,
    /// current IAM, purchase, readiness and canonical disk reads are actual.
    struct ToolFailure {
        holding: DatabasePool,
        control: DatabasePool,
        change: &'static str,
        calls: Arc<AtomicUsize>,
    }
    impl PdfVerifierProcess for ToolFailure {
        async fn verify(
            &self,
            snapshot: AuthorizedPdfSnapshot,
            _: TimestampMillis,
        ) -> Result<PdfVerificationEvidence, PdfVerificationFailure> {
            self.calls.fetch_add(1, Ordering::SeqCst);
            assert_eq!(snapshot.pdf, BODY);
            for pool in [&self.holding, &self.control] {
                assert!(!sqlx::query_scalar::<_,bool>("SELECT EXISTS(SELECT 1 FROM pg_stat_activity WHERE datname=current_database()AND pid<>pg_backend_pid()AND xact_start IS NOT NULL)").fetch_one(pool.raw()).await.unwrap());
            }
            tokio::time::timeout(Duration::from_secs(3),async{match self.change{
                "member"=>{sqlx::query("DELETE FROM legal_members WHERE item_id='legal-item'").execute(self.holding.raw()).await.unwrap();},
                "file"=>{sqlx::query("UPDATE attachments SET revoked_at=$1 WHERE id='source'").bind(NOW).execute(self.holding.raw()).await.unwrap();},
                "purchase"=>{let mut tx=self.holding.raw().begin().await.unwrap();let before=grant_image(&mut tx).await;sqlx::query("UPDATE company_package_grants SET state='inactive',version=version+1 WHERE company_id='company'AND package_id='legal'").execute(&mut *tx).await.unwrap();grant_event(&mut tx,Some(before)).await;tx.commit().await.unwrap();},_=>{}
            }}).await.expect("computation retained a current owner source lease");
            Err(PdfVerificationFailure::WorkerUnavailable)
        }
    }
    #[tokio::test]
    async fn actual_record_purchase_release_and_disk_ports_retain_only_current_tool_failure_evidence()
     {
        fixture::with_database(2, |control| async move {
            fixture::with_database(2, move |holding| async move {
                let (authorizer, clock) = setup(&control, &holding).await;
                seed(authorizer.as_ref(), &holding).await;
                let queued = PgQueuedWorkAuthorizer::new(
                    control.clone(),
                    holding.clone(),
                    HoldingId::new("h001").unwrap(),
                    clock.clone(),
                    holding_registry(),
                );
                let (_root, store) = store();
                let calls = Arc::new(AtomicUsize::new(0));
                let result = run_current_legal_pdf(
                    &queued,
                    source(),
                    configuration(),
                    store,
                    &ToolFailure {
                        holding: holding.clone(),
                        control,
                        change: "",
                        calls: calls.clone(),
                    },
                    clock,
                )
                .await
                .unwrap();
                assert_eq!(result["status"], "indeterminate");
                assert_eq!(calls.load(Ordering::SeqCst), 1);
                assert_eq!(
                    sqlx::query_scalar::<_, String>("SELECT state FROM legal_processing_jobs")
                        .fetch_one(holding.raw())
                        .await
                        .unwrap(),
                    "completed"
                );
                assert!(
                    sqlx::query_scalar::<_, i64>("SELECT count(*)FROM attachment_access_events")
                        .fetch_one(holding.raw())
                        .await
                        .unwrap()
                        >= 2
                );
            })
            .await;
        })
        .await;
    }
    #[tokio::test]
    async fn actual_owner_revocations_during_compute_deny_retention_without_leases() {
        for change in ["member", "purchase", "file"] {
            fixture::with_database(2, move |control| async move {
                fixture::with_database(2, move |holding| async move {
                    let (authorizer, clock) = setup(&control, &holding).await;
                    seed(authorizer.as_ref(), &holding).await;
                    let queued = PgQueuedWorkAuthorizer::new(
                        control.clone(),
                        holding.clone(),
                        HoldingId::new("h001").unwrap(),
                        clock.clone(),
                        holding_registry(),
                    );
                    let (_root, store) = store();
                    let calls = Arc::new(AtomicUsize::new(0));
                    let result = run_current_legal_pdf(
                        &queued,
                        source(),
                        configuration(),
                        store,
                        &ToolFailure {
                            holding: holding.clone(),
                            control,
                            change,
                            calls: calls.clone(),
                        },
                        clock,
                    )
                    .await;
                    assert!(result.is_err(), "{change}");
                    assert_eq!(calls.load(Ordering::SeqCst), 1);
                    assert_eq!(
                        sqlx::query_scalar::<_, i64>(
                            "SELECT count(*)FROM legal_document_inspections"
                        )
                        .fetch_one(holding.raw())
                        .await
                        .unwrap(),
                        0
                    );
                    assert_eq!(
                        sqlx::query_scalar::<_, String>("SELECT state FROM legal_processing_jobs")
                            .fetch_one(holding.raw())
                            .await
                            .unwrap(),
                        "running"
                    );
                })
                .await;
            })
            .await;
        }
    }
    #[cfg(feature = "legal-queue")]
    fn queue_request(
        key: &str,
    ) -> erpx_platform_composition::legal_queue_administration::LegalQueueRequest {
        erpx_platform_composition::legal_queue_administration::LegalQueueRequest {
            key: erpx_platform_shared_server::public::CommandKey::new(key).unwrap(),
            document_id: RecordId::new("legal-document").unwrap(),
            kind: erpx_legal_server::public::LegalProcessingKind::Ocr,
        }
    }
    #[cfg(feature = "legal-queue")]
    #[tokio::test]
    async fn interactive_queue_cannot_opt_out_of_selected_work_grant_cas_with_a_read_flag() {
        use erpx_platform_composition::legal_queue_administration::LegalQueueAdministration;
        fixture::with_database(2, |control| async move {
            fixture::with_database(2, move |holding| async move {
                let (authorizer, clock)=setup(&control,&holding).await;
                seed(authorizer.as_ref(),&holding).await;
                let service=LegalQueueAdministration::new(authorizer,configuration(),clock);
                let mut unpinned=input();unpinned.mutation=false;unpinned.expected=None;
                assert!(matches!(service.queue("acme.example.test",proof(),unpinned.clone(),queue_request("queue-unpinned")).await,Err(PgTransactionError::Business(ref e)) if e.code=="WORK_CONTEXT_CHANGED"));
                assert_eq!(sqlx::query_scalar::<_,i64>("SELECT (SELECT count(*) FROM command_receipts WHERE command_id='queue-unpinned')+(SELECT count(*) FROM legal_processing_jobs WHERE id='queue-unpinned')").fetch_one(holding.raw()).await.unwrap(),0);
                let mut pinned=input();pinned.mutation=false;
                let first=service.queue("acme.example.test",proof(),pinned,queue_request("queue-pinned-read-flag")).await.unwrap();
                assert_eq!(first.state,"queued");
                assert!(matches!(service.queue("acme.example.test",proof(),unpinned,queue_request("queue-pinned-read-flag")).await,Err(PgTransactionError::Business(ref e)) if e.code=="WORK_CONTEXT_CHANGED"));
                assert_eq!(sqlx::query_scalar::<_,i64>("SELECT count(*) FROM legal_processing_jobs WHERE id='queue-pinned-read-flag'").fetch_one(holding.raw()).await.unwrap(),1);
            }).await;
        }).await;
    }
    #[cfg(feature = "legal-queue")]
    #[tokio::test]
    async fn actual_interactive_queue_uses_workflow_before_one_canonical_owner_insert_and_history_replay()
     {
        use erpx_platform_composition::legal_queue_administration::LegalQueueAdministration;
        fixture::with_database(2,|control|async move{fixture::with_database(2,move|holding|async move{
            let(authorizer,clock)=setup(&control,&holding).await;seed(authorizer.as_ref(),&holding).await;
            sqlx::raw_sql("CREATE FUNCTION require_real_receipt_first() RETURNS trigger LANGUAGE plpgsql AS $$ BEGIN IF NOT EXISTS(SELECT 1 FROM command_receipts WHERE command_id=NEW.id AND record_id=NEW.item_id AND operation='legal.processing.ocr') THEN RAISE EXCEPTION 'receipt missing before Legal effect' USING ERRCODE='23514';END IF;RETURN NEW;END $$;CREATE TRIGGER require_legal_receipt BEFORE INSERT ON legal_processing_jobs FOR EACH ROW EXECUTE FUNCTION require_real_receipt_first()").execute(holding.raw()).await.unwrap();
            sqlx::query("UPDATE legal_items SET branch_id='branch' WHERE id='legal-item'").execute(holding.raw()).await.unwrap();
            let mut selected=input();selected.branch_slug=Some("north".into());
            let service=LegalQueueAdministration::new(authorizer,configuration(),clock);
            let first=service.queue("acme.example.test",proof(),selected.clone(),queue_request("actual-queue")).await.unwrap();assert_eq!(first.state,"queued");
            let counts:(i64,i64,i64)=sqlx::query_as("SELECT(SELECT count(*)FROM command_receipts WHERE command_id='actual-queue'),(SELECT count(*)FROM audit_events WHERE command_id='actual-queue'),(SELECT count(*)FROM outbox_events WHERE command_id='actual-queue')").fetch_one(holding.raw()).await.unwrap();assert_eq!(counts,(1,1,1));
            let saved:String=sqlx::query_scalar("SELECT actor_json FROM legal_processing_jobs WHERE id='actual-queue'").fetch_one(holding.raw()).await.unwrap();QueuedWorkBinding::parse(&saved).unwrap();
            let metadata:String=sqlx::query_scalar("SELECT authority_json FROM command_receipts WHERE command_id='actual-queue'").fetch_one(holding.raw()).await.unwrap();let metadata:serde_json::Value=serde_json::from_str(&metadata).unwrap();assert_eq!(metadata["scopeKind"],"holding");assert!(metadata["scopeNodeId"].is_null());assert_eq!(metadata["branchId"],"branch");assert!(metadata["departmentId"].is_null());assert_eq!(metadata["assignmentVersion"],3);assert_eq!(metadata["iam"]["personUserIds"][0],"user");assert!(metadata["iam"].get("hrAppointmentVersion").is_none());
            let mut tx=holding.raw().begin().await.unwrap();let before=grant_image(&mut tx).await;sqlx::query("UPDATE company_package_grants SET state='inactive',version=version+1").execute(&mut *tx).await.unwrap();grant_event(&mut tx,Some(before)).await;tx.commit().await.unwrap();
            assert_eq!(service.queue("acme.example.test",proof(),selected.clone(),queue_request("actual-queue")).await.unwrap(),first);
            assert!(service.queue("acme.example.test",proof(),selected.clone(),queue_request("new-unpurchased")).await.is_err());
            sqlx::query("DELETE FROM legal_members WHERE item_id='legal-item'").execute(holding.raw()).await.unwrap();
            assert!(service.queue("acme.example.test",proof(),selected.clone(),queue_request("actual-queue")).await.is_err());
            assert_eq!(sqlx::query_scalar::<_,i64>("SELECT count(*)FROM audit_events WHERE command_id='actual-queue'").fetch_one(holding.raw()).await.unwrap(),1);
        }).await;}).await;
    }
    #[cfg(feature = "legal-queue")]
    #[tokio::test]
    async fn actual_queue_audit_failure_and_rate_denial_roll_back_workflow_and_owner_effects() {
        use erpx_platform_composition::legal_queue_administration::LegalQueueAdministration;
        fixture::with_database(2,|control|async move{fixture::with_database(2,move|holding|async move{
            let(authorizer,clock)=setup(&control,&holding).await;seed(authorizer.as_ref(),&holding).await;
            sqlx::raw_sql("CREATE FUNCTION deny_queue_audit() RETURNS trigger LANGUAGE plpgsql AS $$ BEGIN IF NEW.command_id='queue-failed-audit' THEN RAISE EXCEPTION 'synthetic audit denial' USING ERRCODE='23514';END IF;RETURN NEW;END $$;CREATE TRIGGER deny_legal_audit BEFORE INSERT ON audit_events FOR EACH ROW EXECUTE FUNCTION deny_queue_audit()").execute(holding.raw()).await.unwrap();
            let service=LegalQueueAdministration::new(authorizer,configuration(),clock);
            assert!(matches!(service.queue("acme.example.test",proof(),input(),queue_request("queue-failed-audit")).await,Err(PgTransactionError::Persistence(ref e))if e.sql_state()==Some("23514")));
            assert_eq!(sqlx::query_scalar::<_,i64>("SELECT(SELECT count(*)FROM command_receipts WHERE command_id='queue-failed-audit')+(SELECT count(*)FROM legal_processing_jobs WHERE id='queue-failed-audit')+(SELECT count(*)FROM audit_events WHERE command_id='queue-failed-audit')+(SELECT count(*)FROM outbox_events WHERE command_id='queue-failed-audit')").fetch_one(holding.raw()).await.unwrap(),0);
            sqlx::query("INSERT INTO legal_processing_jobs(id,company_id,item_id,document_id,checksum,kind,state,actor_json,created_by,created_at)SELECT 'rate-'||n,'company','legal-item','legal-document',repeat('a',64),'ocr','queued','{}','user',$1 FROM generate_series(1,20)n").bind(NOW).execute(holding.raw()).await.unwrap();
            assert!(matches!(service.queue("acme.example.test",proof(),input(),queue_request("queue-rate-denied")).await,Err(PgTransactionError::Business(ref e))if e.code=="LEGAL_PROCESSING_RATE_LIMIT"));
            assert_eq!(sqlx::query_scalar::<_,i64>("SELECT count(*)FROM command_receipts WHERE command_id='queue-rate-denied'").fetch_one(holding.raw()).await.unwrap(),0);
        }).await;}).await;
    }
    #[cfg(feature = "legal-queue")]
    #[tokio::test]
    async fn interactive_queue_observes_inserted_owner_denial_after_pre_snapshot_lock_wait() {
        use erpx_platform_composition::legal_queue_administration::LegalQueueAdministration;
        fixture::with_database(2,|control|async move{fixture::with_database(3,move|holding|async move{
            let(authorizer,clock)=setup(&control,&holding).await;seed(authorizer.as_ref(),&holding).await;
            let mut writer=holding.raw().begin().await.unwrap();sqlx::query("INSERT INTO legal_destructions(id,item_id,policy_id,policy_version,requested_by,state,reason,manifest,created_at)VALUES('new-denial','legal-item','synthetic-policy',1,'user','executing','Synthetic denial','[]',0)").execute(&mut *writer).await.unwrap();
            let service=LegalQueueAdministration::new(authorizer,configuration(),clock);
            let reader=tokio::spawn(async move{service.queue("acme.example.test",proof(),input(),queue_request("denied-after-wait")).await});
            tokio::time::timeout(Duration::from_secs(4),async{loop{let waits:bool=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM pg_locks WHERE relation='legal_destructions'::regclass AND mode='ShareRowExclusiveLock'AND NOT granted)").fetch_one(holding.raw()).await.unwrap();if waits{break;}tokio::time::sleep(Duration::from_millis(10)).await;}}).await.expect("reader must wait for actual owner source lock");
            writer.commit().await.unwrap();assert!(matches!(reader.await.unwrap(),Err(PgTransactionError::Business(_))));
            assert_eq!(sqlx::query_scalar::<_,i64>("SELECT(SELECT count(*)FROM command_receipts WHERE command_id='denied-after-wait')+(SELECT count(*)FROM legal_processing_jobs WHERE id='denied-after-wait')").fetch_one(holding.raw()).await.unwrap(),0);
        }).await;}).await;
    }
    #[derive(Clone)]
    struct SyntheticOperationalAdmission(bool);
    impl erpx_platform_composition::legal_system_worker::LegalOperationalAdmission
        for SyntheticOperationalAdmission
    {
        fn permits(&self, _: erpx_legal_server::public::LegalProcessingKind, _: i64) -> bool {
            self.0
        }
    }
    #[tokio::test]
    async fn actual_company_claim_policy_needs_current_release_purchase_and_operational_admission()
    {
        use erpx_platform_composition::legal_system_worker::LegalSystemWorker;
        fixture::with_database(2,|control|async move{fixture::with_database(2,move|holding|async move{
            let(authorizer,clock)=setup(&control,&holding).await;seed(authorizer.as_ref(),&holding).await;
            sqlx::query("UPDATE legal_processing_jobs SET state='queued',lease_token=NULL,lease_until=NULL,attempts=0").execute(holding.raw()).await.unwrap();
            let unready=LegalSystemWorker::new(holding.clone(),configuration(),SyntheticOperationalAdmission(false),clock.clone());
            assert!(unready.claim(None).await.unwrap().claim.is_none());
            let mut production=configuration();production.release_mode=ScheduledReleaseMode::Production;
            let unreleased=LegalSystemWorker::new(holding.clone(),production,SyntheticOperationalAdmission(true),clock.clone());
            assert!(unreleased.claim(None).await.unwrap().claim.is_none());
            let mut tx=holding.raw().begin().await.unwrap();let before=grant_image(&mut tx).await;
            sqlx::query("UPDATE company_package_grants SET state='inactive',version=version+1").execute(&mut *tx).await.unwrap();grant_event(&mut tx,Some(before)).await;tx.commit().await.unwrap();
            let ready=LegalSystemWorker::new(holding.clone(),configuration(),SyntheticOperationalAdmission(true),clock.clone());
            assert!(ready.claim(None).await.unwrap().claim.is_none());
            let mut tx=holding.raw().begin().await.unwrap();let before=grant_image(&mut tx).await;
            sqlx::query("UPDATE company_package_grants SET state='active',version=version+1").execute(&mut *tx).await.unwrap();grant_event(&mut tx,Some(before)).await;tx.commit().await.unwrap();
            let claim=ready.claim(None).await.unwrap().claim.expect("current owners should permit the trusted system claim");
            assert_eq!(claim.lease().attempts,1);
            // Claim creates no personal authority: an actual role withdrawal
            // denies content work, while only this exact claim may close failed.
            sqlx::query("UPDATE iam_roles SET status='archived' WHERE id='custom_native_authority'").execute(holding.raw()).await.unwrap();
            let queued=PgQueuedWorkAuthorizer::new(control.clone(),holding.clone(),HoldingId::new("h001").unwrap(),clock.clone(),holding_registry());
            let source=LegalQueuedSource::new(HoldingId::new("h001").unwrap(),CompanyId::new("company").unwrap(),claim.lease().job.id.clone(),claim.lease().token.clone());
            let(_root,store)=store();let calls=Arc::new(AtomicUsize::new(0));
            assert!(run_current_legal_pdf(&queued,source,configuration(),store,&ToolFailure{holding:holding.clone(),control,change:"",calls:calls.clone()},clock).await.is_err());
            assert_eq!(calls.load(Ordering::SeqCst),0);
            ready.fail_claim(claim,"LEGAL_CURRENT_AUTHORITY_OR_SOURCE_CHANGED").await.unwrap();
            assert_eq!(sqlx::query_scalar::<_,String>("SELECT state FROM legal_processing_jobs").fetch_one(holding.raw()).await.unwrap(),"failed");
            assert_eq!(sqlx::query_scalar::<_,i64>("SELECT count(*)FROM legal_document_inspections").fetch_one(holding.raw()).await.unwrap(),0);
            assert_eq!(sqlx::query_scalar::<_,i64>("SELECT count(*)FROM attachment_access_events").fetch_one(holding.raw()).await.unwrap(),0);
        }).await;}).await;
    }
    #[cfg(feature = "legal-document-worker")]
    struct ExtractionPort {
        holding: DatabasePool,
        control: DatabasePool,
        change: bool,
        fail: bool,
    }
    #[cfg(feature = "legal-document-worker")]
    impl erpx_legal_server::public::DocumentExtractor for ExtractionPort {
        async fn extract_with_budget(
            &self,
            input: erpx_legal_server::public::DocumentExtractionInput,
            budget: erpx_legal_server::public::DocumentComputeBudget,
        ) -> Result<
            erpx_legal_server::public::DocumentExtractionReport,
            erpx_legal_server::public::DocumentExtractionFailure,
        > {
            use erpx_legal_server::public::*;
            assert_eq!(input.bytes(), BODY);
            assert_eq!(budget.millis(), 540_000);
            for pool in [&self.holding, &self.control] {
                assert!(!sqlx::query_scalar::<_,bool>("SELECT EXISTS(SELECT 1 FROM pg_stat_activity WHERE datname=current_database()AND pid<>pg_backend_pid()AND xact_start IS NOT NULL)").fetch_one(pool.raw()).await.unwrap());
            }
            if self.change {
                tokio::time::timeout(
                    Duration::from_secs(3),
                    sqlx::query("UPDATE attachments SET revoked_at=$1 WHERE id='source'")
                        .bind(NOW)
                        .execute(self.holding.raw()),
                )
                .await
                .expect("OCR retained owner locks during computation")
                .unwrap();
            }
            if self.fail {
                return Err(DocumentExtractionFailure::ToolFailed);
            }
            finish_document_extraction(
                &input.checksum_sha256,
                DocumentExtractionKind::Original(LegalDocumentMediaType::Pdf),
                ExtractedDocument {
                    method: ExtractionMethod::PdfText,
                    text: "Synthetic drafted text".into(),
                    pages: vec![ExtractedPage {
                        page: 1,
                        text: "Synthetic drafted text".into(),
                    }],
                },
            )
        }
    }
    #[cfg(feature = "legal-document-worker")]
    #[tokio::test]
    async fn actual_ocr_owner_ports_split_compute_and_atomically_retain_success_or_terminal_failure()
     {
        use erpx_legal_server::public::document_processing::LegalExtractionRetention;
        for fail in [false, true] {
            fixture::with_database(2, move |control| async move {
                fixture::with_database(2, move |holding| async move {
                    let (authorizer, clock) = setup(&control, &holding).await;
                    seed(authorizer.as_ref(), &holding).await;
                    sqlx::query("UPDATE legal_processing_jobs SET kind='ocr'")
                        .execute(holding.raw())
                        .await
                        .unwrap();
                    let queued = PgQueuedWorkAuthorizer::new(
                        control.clone(),
                        holding.clone(),
                        HoldingId::new("h001").unwrap(),
                        clock.clone(),
                        holding_registry(),
                    );
                    let (_root, store) = store();
                    let result = erpx_platform_composition::legal_document_bridge::run_current_legal_extraction(
                        &queued,
                        source(),
                        configuration(),
                        store,
                        &ExtractionPort {
                            holding: holding.clone(),
                            control,
                            change: false,
                            fail,
                        },
                        clock,
                    )
                    .await
                    .unwrap();
                    let (state, result_json, error): (String, Option<String>, Option<String>) =
                        sqlx::query_as("SELECT state,result_json,error FROM legal_processing_jobs")
                            .fetch_one(holding.raw())
                            .await
                            .unwrap();
                    let inspections: i64 =
                        sqlx::query_scalar("SELECT count(*)FROM legal_document_inspections")
                            .fetch_one(holding.raw())
                            .await
                            .unwrap();
                    let audits: i64 = sqlx::query_scalar(
                        "SELECT count(*)FROM legal_access_events WHERE action='document.ocr'",
                    )
                    .fetch_one(holding.raw())
                    .await
                    .unwrap();
                    if fail {
                        assert!(matches!(result, LegalExtractionRetention::Failed { .. }));
                        assert_eq!(state, "failed");
                        assert!(result_json.is_none());
                        assert_eq!(error.as_deref(), Some("DOCUMENT_EXTRACT_TOOL_FAILED"));
                        assert_eq!((inspections, audits), (0, 0));
                    } else {
                        let LegalExtractionRetention::Completed(value) = result else {
                            panic!("expected successful retained extraction")
                        };
                        assert_eq!(value["text"], "Synthetic drafted text");
                        assert_eq!(state, "completed");
                        assert!(result_json.is_some());
                        assert!(error.is_none());
                        assert_eq!((inspections, audits), (1, 1));
                    }
                })
                .await;
            })
            .await;
        }
    }
    #[cfg(feature = "legal-document-worker")]
    #[tokio::test]
    async fn actual_ocr_original_revocation_during_compute_blocks_fresh_retention() {
        fixture::with_database(2, |control| async move {
            fixture::with_database(2, move |holding| async move {
                let (authorizer, clock) = setup(&control, &holding).await;
                seed(authorizer.as_ref(), &holding).await;
                sqlx::query("UPDATE legal_processing_jobs SET kind='ocr'")
                    .execute(holding.raw())
                    .await
                    .unwrap();
                let queued = PgQueuedWorkAuthorizer::new(
                    control.clone(),
                    holding.clone(),
                    HoldingId::new("h001").unwrap(),
                    clock.clone(),
                    holding_registry(),
                );
                let (_root, store) = store();
                let denied =
                    erpx_platform_composition::legal_document_bridge::run_current_legal_extraction(
                        &queued,
                        source(),
                        configuration(),
                        store,
                        &ExtractionPort {
                            holding: holding.clone(),
                            control,
                            change: true,
                            fail: false,
                        },
                        clock,
                    )
                    .await;
                assert!(denied.is_err());
                assert_eq!(
                    sqlx::query_scalar::<_, i64>("SELECT count(*)FROM legal_document_inspections")
                        .fetch_one(holding.raw())
                        .await
                        .unwrap(),
                    0
                );
                assert_eq!(
                    sqlx::query_scalar::<_, String>("SELECT state FROM legal_processing_jobs")
                        .fetch_one(holding.raw())
                        .await
                        .unwrap(),
                    "running"
                );
            })
            .await;
        })
        .await;
    }
    #[tokio::test]
    async fn actual_unbuilt_production_release_denies_before_any_compute_or_file_audit() {
        fixture::with_database(2, |control| async move {
            fixture::with_database(2, move |holding| async move {
                let (authorizer, clock) = setup(&control, &holding).await;
                seed(authorizer.as_ref(), &holding).await;
                let queued = PgQueuedWorkAuthorizer::new(
                    control.clone(),
                    holding.clone(),
                    HoldingId::new("h001").unwrap(),
                    clock.clone(),
                    holding_registry(),
                );
                let (_root, store) = store();
                let calls = Arc::new(AtomicUsize::new(0));
                let mut config = configuration();
                config.release_mode = ScheduledReleaseMode::Production;
                let result = run_current_legal_pdf(
                    &queued,
                    source(),
                    config,
                    store,
                    &ToolFailure {
                        holding: holding.clone(),
                        control,
                        change: "",
                        calls: calls.clone(),
                    },
                    clock,
                )
                .await;
                assert!(matches!(result, Err(PgTransactionError::Business(_))));
                assert_eq!(calls.load(Ordering::SeqCst), 0);
                assert_eq!(
                    sqlx::query_scalar::<_, i64>("SELECT count(*)FROM attachment_access_events")
                        .fetch_one(holding.raw())
                        .await
                        .unwrap(),
                    0
                );
            })
            .await;
        })
        .await;
    }

    #[cfg(feature = "legal-queue")]
    #[tokio::test]
    async fn actual_processing_polling_uses_current_item_history_and_exact_public_wire() {
        use erpx_platform_composition::legal_processing_status::LegalProcessingStatusService;
        fixture::with_database(2,|control|async move{fixture::with_database(2,move|holding|async move{
            let(authorizer,clock)=setup(&control,&holding).await;seed(authorizer.as_ref(),&holding).await;
            sqlx::query("UPDATE legal_processing_jobs SET state='completed',result_json=$1,error=NULL,actor_json='not-an-authority-snapshot' WHERE id='legal-job'").bind(r#"{"status":"indeterminate","warnings":["Synthetic preserved result"]}"#).execute(holding.raw()).await.unwrap();
            let service=LegalProcessingStatusService::new(authorizer,configuration(),clock);
            let mut selected=input();selected.expected=None;
            let read=||service.read("acme.example.test",proof(),selected.clone(),RecordId::new("legal-job").unwrap());
            let value=serde_json::to_value(read().await.unwrap()).unwrap();
            assert_eq!(value,serde_json::json!({"id":"legal-job","item_id":"legal-item","document_id":"legal-document","state":"completed","error":null,"attempts":1,"jobId":"legal-job","result":{"status":"indeterminate","warnings":["Synthetic preserved result"]}}));
            assert!(value.get("actor_json").is_none());assert!(value.get("result_json").is_none());
            let mut tx=holding.raw().begin().await.unwrap();let before=grant_image(&mut tx).await;
            sqlx::query("UPDATE company_package_grants SET state='inactive',version=version+1").execute(&mut *tx).await.unwrap();grant_event(&mut tx,Some(before)).await;tx.commit().await.unwrap();
            // Retained History survives a removed NewWork grant. Polling is an
            // item read and never requires new document/processing purchases.
            assert_eq!(serde_json::to_value(read().await.unwrap()).unwrap(),value);
            sqlx::query("UPDATE legal_settings SET enabled=false").execute(holding.raw()).await.unwrap();
            assert_eq!(serde_json::to_value(read().await.unwrap()).unwrap(),value);
            sqlx::query("DELETE FROM legal_members WHERE item_id='legal-item'").execute(holding.raw()).await.unwrap();
            assert!(read().await.is_err());
            sqlx::query("UPDATE legal_processing_jobs SET result_json='not-json' WHERE id='legal-job'").execute(holding.raw()).await.unwrap();
            assert!(matches!(read().await,Err(PgTransactionError::Business(error)) if error.code=="LEGAL_NOT_FOUND"));
            sqlx::query("UPDATE legal_processing_jobs SET result_json=repeat('x',3145729),error=repeat('x',65537) WHERE id='legal-job'").execute(holding.raw()).await.unwrap();
            assert!(matches!(read().await,Err(PgTransactionError::Business(error)) if error.code=="LEGAL_NOT_FOUND"));
            assert_eq!(sqlx::query_scalar::<_,i64>("SELECT count(*)FROM attachment_access_events").fetch_one(holding.raw()).await.unwrap(),0);
        }).await;}).await;
    }
    #[cfg(feature = "legal-queue")]
    #[tokio::test]
    async fn actual_processing_polling_denies_revocation_and_invalid_bounded_sources() {
        use erpx_platform_composition::legal_processing_status::LegalProcessingStatusService;
        fixture::with_database(2,|control|async move{fixture::with_database(2,move|holding|async move{
            let(authorizer,clock)=setup(&control,&holding).await;seed(authorizer.as_ref(),&holding).await;
            let service=LegalProcessingStatusService::new(authorizer,configuration(),clock);
            let read=||service.read("acme.example.test",proof(),input(),RecordId::new("legal-job").unwrap());
            assert!(read().await.unwrap().result.is_none());
            for value in ["not-json".to_owned(),"x".repeat(3*1024*1024+1)] {
                sqlx::query("UPDATE legal_processing_jobs SET result_json=$1").bind(value).execute(holding.raw()).await.unwrap();assert!(read().await.is_err());
            }
            sqlx::query("UPDATE legal_processing_jobs SET result_json=NULL,error=repeat('x',65537)").execute(holding.raw()).await.unwrap();assert!(read().await.is_err());
            sqlx::raw_sql("UPDATE legal_processing_jobs SET error=NULL;UPDATE assignments SET valid_until=valid_from+1 WHERE id='grant'").execute(holding.raw()).await.unwrap();
            assert!(read().await.is_err());
        }).await;}).await;
    }
    #[cfg(feature = "legal-queue")]
    #[tokio::test]
    async fn processing_status_witness_cannot_cross_transaction_or_hide_local_row_rewrites() {
        use erpx_legal_server::public::processing_status::load_legal_processing_status;
        fixture::with_database(2, |control| async move {
            fixture::with_database(2, move |holding| async move {
                let (authorizer, _) = setup(&control, &holding).await;
                seed(authorizer.as_ref(), &holding).await;
                let company = CompanyId::new("company").unwrap();
                let id = RecordId::new("legal-job").unwrap();
                let mut tx = holding.raw().begin().await.unwrap();
                sqlx::query("SET TRANSACTION ISOLATION LEVEL SERIALIZABLE")
                    .execute(&mut *tx)
                    .await
                    .unwrap();
                let source = load_legal_processing_status(&mut tx, &company, &id)
                    .await
                    .unwrap();
                sqlx::query(
                    "UPDATE legal_processing_jobs SET error='changed' WHERE id='legal-job'",
                )
                .execute(&mut *tx)
                .await
                .unwrap();
                assert!(source.require_current(&mut tx).await.is_err());
                tx.rollback().await.unwrap();
                let mut tx = holding.raw().begin().await.unwrap();
                sqlx::query("SET TRANSACTION ISOLATION LEVEL SERIALIZABLE")
                    .execute(&mut *tx)
                    .await
                    .unwrap();
                let source = load_legal_processing_status(&mut tx, &company, &id)
                    .await
                    .unwrap();
                tx.commit().await.unwrap();
                let mut other = holding.raw().begin().await.unwrap();
                sqlx::query("SET TRANSACTION ISOLATION LEVEL SERIALIZABLE")
                    .execute(&mut *other)
                    .await
                    .unwrap();
                assert!(source.require_current(&mut other).await.is_err());
                other.rollback().await.unwrap();
            })
            .await;
        })
        .await;
    }
}

/// Native counterpart of the retired TypeScript counsel-spending integration:
/// one Legal unit owns the Records draft, the counsel link and the outer
/// receipt. A late outer outbox failure must roll back all three effects.
#[tokio::test]
async fn finance_prepare_rolls_back_every_effect_and_replays_from_one_legal_unit() {
    use erpx_platform_composition::legal::{LegalConfiguration, LegalService};
    use serde_json::json;

    citation_review::account::with_system(|system| async move {
        let p = citation_review::setup(system).await;
        let db = p.system.holdings[0].raw();
        sqlx::raw_sql("INSERT INTO iam_roles(company_id,id,name,built_in,published_revision,status) VALUES('*','custom_legal_finance','Synthetic Legal finance actor',false,1,'active'); INSERT INTO iam_role_revisions(company_id,role_id,revision,permissions_json,grantable_json,scopes_json,created_by,created_at) VALUES('*','custom_legal_finance',1,'[\"legal.read\",\"legal.edit\",\"module.legal.read\"]','[]','[\"holding\",\"branch\",\"department\"]','synthetic-fixture',0); UPDATE assignments SET role='custom_legal_finance',modules_json='[\"legal\"]',valid_from=0,valid_until=4102444800000,revoked_at=NULL WHERE user_id='fixture-a' AND company_id='company'; INSERT INTO legal_settings(company_id,enabled) VALUES('company',true); INSERT INTO legal_items(id,company_id,kind,title,description,classification,country,jurisdiction,language,currency,timezone,priority,owner_id,created_by,state,version,created_at,updated_at) VALUES('counsel-finance-item','company','counsel','Outside counsel','','internal','TH','TH','en','THB','Asia/Bangkok','normal','fixture-a','fixture-a','draft',1,0,0); INSERT INTO legal_counsel(item_id,data) VALUES('counsel-finance-item','{\"firm\":\"Fixture firm\"}'); INSERT INTO hr_people(id,user_id,company_id,legal_name,country_code,created_by,created_at,updated_at) VALUES('finance-person','fixture-a','company','Fixture Person','TH','fixture-a',0,0); INSERT INTO hr_engagements(id,person_id,company_id,worker_type,employment_type,status,start_date,job_title,currency,created_by,created_at,updated_at) VALUES('finance-engagement','finance-person','company','employee','salaried','active','2000-01-01','Counsel','THB','fixture-a',0,0);")
            .execute(db)
            .await
            .unwrap();
        let service = LegalService::new(
            p.authorizer.clone(),
            LegalConfiguration::new(
                HoldingId::new("h001").unwrap(),
                "acme".into(),
                CompanyId::new("company").unwrap(),
            ),
            p.system.scenario.clock.clone(),
        );
        let body = json!({
            "action": "finance.prepare",
            "id": "counsel-finance-item",
            "expectedVersion": 1,
            "summary": "Fictional legal research",
            "estimatedCost": "10.00",
        });
        let k = "legal-finance-prepare-0001";
        let request_id = format!("request-{k}:purchase");
        let call = |body: serde_json::Value, key: String| {
            let selection = p.maker_selection.clone();
            let proof = p.maker.clone();
            let service = &service;
            async move {
                service
                    .command(
                        "acme.example.test",
                        proof,
                        move || Ok(selection),
                        body,
                        key,
                        "synthetic-request-hash".into(),
                    )
                    .await
            }
        };
        sqlx::raw_sql("CREATE FUNCTION legal_finance_late_outbox() RETURNS trigger LANGUAGE plpgsql AS $$ BEGIN RAISE EXCEPTION 'LEGAL_FINANCE_LATE_OUTBOX' USING ERRCODE='23514'; END $$; CREATE TRIGGER legal_finance_late_outbox AFTER INSERT ON outbox_events FOR EACH ROW WHEN (NEW.event_type='legal.finance.prepare') EXECUTE FUNCTION legal_finance_late_outbox();")
            .execute(db)
            .await
            .unwrap();
        assert!(call(body.clone(), k.into()).await.is_err());
        sqlx::raw_sql("DROP TRIGGER legal_finance_late_outbox ON outbox_events; DROP FUNCTION legal_finance_late_outbox();")
            .execute(db)
            .await
            .unwrap();
        let exists: bool = sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM employee_requests WHERE id=$1)")
            .bind(&request_id)
            .fetch_one(db)
            .await
            .unwrap();
        assert!(!exists, "the Records draft must roll back with the Legal unit");
        let (version, data): (i32, serde_json::Value) = sqlx::query_as(
            "SELECT i.version,c.data FROM legal_items i JOIN legal_counsel c ON c.item_id=i.id WHERE i.id='counsel-finance-item'",
        )
        .fetch_one(db)
        .await
        .unwrap();
        assert_eq!(version, 1);
        assert!(data.get("financeReference").is_none());
        for id in [k.to_owned(), format!("{k}:purchase"), format!("{k}:link")] {
            for table in ["command_receipts", "audit_events", "outbox_events"] {
                let sql = sqlx::AssertSqlSafe(format!("SELECT count(*) FROM {table} WHERE command_id=$1"));
                let count: i64 = sqlx::query_scalar(sql).bind(&id).fetch_one(db).await.unwrap();
                assert_eq!(count, 0, "{table}/{id}");
            }
        }
        let first = call(body.clone(), k.into()).await.unwrap();
        assert_eq!(first.data["id"], json!("counsel-finance-item"));
        assert_eq!(first.data["version"], json!(2));
        assert_eq!(first.data["requestId"], json!(request_id));
        assert_eq!(call(body, k.into()).await.unwrap().data, first.data);
        let (version, data): (i32, serde_json::Value) = sqlx::query_as(
            "SELECT i.version,c.data FROM legal_items i JOIN legal_counsel c ON c.item_id=i.id WHERE i.id='counsel-finance-item'",
        )
        .fetch_one(db)
        .await
        .unwrap();
        assert_eq!(version, 2);
        assert_eq!(data["financeReference"], json!(request_id));
        let updates: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM legal_events WHERE item_id='counsel-finance-item' AND action='update'",
        )
        .fetch_one(db)
        .await
        .unwrap();
        assert_eq!(updates, 1);
        for id in [k.to_owned(), format!("{k}:purchase"), format!("{k}:link")] {
            for table in ["command_receipts", "audit_events", "outbox_events"] {
                let sql = sqlx::AssertSqlSafe(format!("SELECT count(*) FROM {table} WHERE command_id=$1"));
                let count: i64 = sqlx::query_scalar(sql).bind(&id).fetch_one(db).await.unwrap();
                assert_eq!(count, 1, "{table}/{id}");
            }
        }
    })
    .await;
}
