#![allow(dead_code)]
#[path = "../../support/finance/review-composition.rs"]
mod facts;

use erpx_commercial_server::public::purchases::{
    PackageEnforcementMode, current_package_catalogue,
};
use erpx_files_server::public::{
    attachment_content::{ContentVariant, read_private_attachment_source},
    canonical_original::LocalOriginalStore,
};
use erpx_identity_access_server::public::effective_authority::{
    WorkAuthorizationRequest, WorkPermissionRequirement,
};
use erpx_identity_access_server::public::work_context::{
    ExpectedWorkSelection, HoldingWorkspaceRequest,
};
use erpx_platform_composition::local_holding_original_store;
use erpx_platform_composition::talent_attachment_content::{
    TalentAttachmentContentConfiguration, TalentLinkRead, read_talent_link_content,
};
use erpx_platform_composition::talent_attachment_leases::{
    TalentAttachmentSources, lock_talent_attachment_sources,
};
use erpx_platform_runtime_server::public::postgres::{DatabasePool, PgTransactionError};
use erpx_platform_shared_server::public::{AssignmentId, BusinessError, CompanyId, RecordId};
use erpx_talent_server::public::attachment_lease::{Route, TalentTarget};
use facts::{Prepared, account, setup};
use sha2::{Digest, Sha256};
use std::sync::Arc;

const BODY: &[u8] = b"Original private candidate CV retained under Legal hold";
const NOW: i64 = 1800000000000;

fn checksum(body: &[u8]) -> String {
    hex::encode(Sha256::digest(body))
}

fn write_object(root: &std::path::Path, key: &str, body: &[u8]) {
    let dir = root.join(hex::encode(Sha256::digest(key.as_bytes())));
    std::fs::create_dir_all(&dir).unwrap();
    let version = "00000000-0000-0000-0000-000000000001";
    std::fs::write(dir.join(version), body).unwrap();
    std::fs::write(
        dir.join("current.json"),
        serde_json::to_vec(&serde_json::json!({
            "key": key,
            "version": version,
            "size": body.len(),
            "etag": checksum(body),
        }))
        .unwrap(),
    )
    .unwrap();
}

fn config(store: Arc<LocalOriginalStore>) -> TalentAttachmentContentConfiguration {
    TalentAttachmentContentConfiguration {
        store: Some(local_holding_original_store(store)),
        catalogue: Arc::new(current_package_catalogue().unwrap()),
        mode: Ok(PackageEnforcementMode::Enforced),
        scheduled_release: false,
    }
}

fn access() -> WorkAuthorizationRequest {
    WorkAuthorizationRequest {
        permission: WorkPermissionRequirement::Exact("talent.documents.read".into()),
        module: Some("finance".into()),
        destination: "talent/files".into(),
        api: true,
    }
}

fn candidate_route(prefix: &str) -> Route {
    Route::new(
        format!("set-cand-{prefix}"),
        TalentTarget::Candidate,
        format!("cand-{prefix}"),
        "cv".into(),
        "record".into(),
        None,
    )
    .unwrap()
}

fn offer_route(prefix: &str) -> Route {
    Route::new(
        format!("set-offer-{prefix}"),
        TalentTarget::Offer,
        format!("offer-{prefix}"),
        "offer_document".into(),
        "record".into(),
        None,
    )
    .unwrap()
}

async fn seed_talent(pool: &DatabasePool, company: &str, prefix: &str, branch: &str) {
    sqlx::query("INSERT INTO talent_requisitions(id,company_id,branch_id,department_id,job_title,openings,target_start_date,description,status,created_by,version,created_at,updated_at) VALUES($1,$2,$3,NULL,'Service specialist',1,'2027-01-01','Original requisition','open','fixture-a',2,1,1)")
        .bind(format!("req-{prefix}"))
        .bind(company)
        .bind(branch)
        .execute(pool.raw())
        .await
        .unwrap();
    sqlx::query("INSERT INTO talent_candidates(id,company_id,legal_name,email,phone,consent_evidence,consented_at,retention_until,status,created_by,version,created_at,updated_at) VALUES($1,$2,'Anong Candidate',$3,'0812345678','Signed consent',1,'2027-01-01','active','fixture-a',1,1,1)")
        .bind(format!("cand-{prefix}"))
        .bind(company)
        .bind(format!("cand-{prefix}@example.test"))
        .execute(pool.raw())
        .await
        .unwrap();
    sqlx::query("INSERT INTO talent_applications(id,company_id,requisition_id,requisition_version,candidate_id,status,owner_id,created_by,version,created_at,updated_at) VALUES($1,$2,$3,2,$4,'selected','fixture-a','fixture-a',1,1,1)")
        .bind(format!("app-{prefix}"))
        .bind(company)
        .bind(format!("req-{prefix}"))
        .bind(format!("cand-{prefix}"))
        .execute(pool.raw())
        .await
        .unwrap();
    sqlx::query("INSERT INTO talent_offers(id,company_id,application_id,application_version,currency,base_amount_minor,start_date,expires_on,terms,status,created_by,version,created_at,updated_at) VALUES($1,$2,$3,1,'THB',4500050,'2026-12-01','2026-12-15','Twelve-month contract','accepted','fixture-a',1,1,1)")
        .bind(format!("offer-{prefix}"))
        .bind(company)
        .bind(format!("app-{prefix}"))
        .execute(pool.raw())
        .await
        .unwrap();
}

async fn seed_file(
    pool: &DatabasePool,
    company: &str,
    prefix: &str,
    target_type: &str,
    target_id: &str,
    purpose: &str,
    object_key: &str,
) {
    let created_at = NOW - 10_000;
    sqlx::query("INSERT INTO upload_intents(id,owner_type,owner_id,purpose,original_name,media_type,declared_bytes,actual_bytes,checksum_sha256,staging_key,revision,status,created_by,expires_at,created_at,updated_at,company_id) VALUES($1,'asset',$2,$3,'evidence.pdf','application/pdf',$4,$4,$5,$6,1,'uploaded','fixture-a',$7,$8,$8,$9)")
        .bind(format!("upload-{prefix}"))
        .bind(target_id)
        .bind(purpose)
        .bind(BODY.len() as i64)
        .bind(checksum(BODY))
        .bind(format!("staging/{prefix}"))
        .bind(created_at + 10_000)
        .bind(created_at)
        .bind(company)
        .execute(pool.raw())
        .await
        .unwrap();
    sqlx::query("INSERT INTO attachments(id,upload_id,owner_type,owner_id,purpose,object_key,revision,original_name,media_type,bytes,checksum_sha256,created_by,created_at,company_id,detected_media_type,source_state,scanned_at,scanner_definition_at,preview_object_key,preview_media_type,preview_checksum_sha256,preview_bytes) VALUES($1,$2,'asset',$3,$4,$5,1,'evidence.pdf','application/pdf',$6,$7,'fixture-a',$8,$9,'application/pdf','available',$8,$8,$10,'image/webp',$7,$11)")
        .bind(format!("source-{prefix}"))
        .bind(format!("upload-{prefix}"))
        .bind(target_id)
        .bind(purpose)
        .bind(object_key)
        .bind(BODY.len() as i64)
        .bind(checksum(BODY))
        .bind(created_at)
        .bind(company)
        .bind(format!("preview/{prefix}"))
        .bind((BODY.len() * 2) as i64)
        .execute(pool.raw())
        .await
        .unwrap();
    sqlx::query("INSERT INTO attachment_sets(id,company_id,branch_id,target_type,target_id,component_kind,purpose_key,expected_target_version,policy_version,classification,audience_json,required_count,max_files,state,bound_at,bound_command_id,created_by,created_at,updated_at) VALUES($1,$2,'branch-1',$3,$4,'record',$5,1,1,'restricted','{}',1,10,'bound',$6,$7,'fixture-a',$8,$8)")
        .bind(format!("set-{prefix}"))
        .bind(company)
        .bind(target_type)
        .bind(target_id)
        .bind(purpose)
        .bind(created_at + 5)
        .bind(format!("bind-{prefix}"))
        .bind(created_at)
        .execute(pool.raw())
        .await
        .unwrap();
    sqlx::query("INSERT INTO attachment_links(id,set_id,attachment_id,state,binding_type,binding_id,bound_at,created_by,created_at,expires_at) VALUES($1,$2,$3,'bound','record',$4,$5,'fixture-a',$6,$7)")
        .bind(format!("link-{prefix}"))
        .bind(format!("set-{prefix}"))
        .bind(format!("source-{prefix}"))
        .bind(format!("record-{prefix}"))
        .bind(created_at + 5)
        .bind(created_at)
        .bind(created_at + 3_600_000)
        .execute(pool.raw())
        .await
        .unwrap();
}

async fn seed_all(pool: &DatabasePool) {
    sqlx::raw_sql("INSERT INTO iam_role_revisions(company_id,role_id,revision,permissions_json,grantable_json,scopes_json,created_by,created_at) VALUES('*','custom_finance_review',2,'[\"finance.read\",\"finance.write\",\"finance.approve\",\"module.finance.read\",\"talent.documents.read\",\"talent.documents.manage\"]','[]','[\"holding\",\"branch\",\"department\"]','synthetic-fixture',0) ON CONFLICT DO NOTHING;UPDATE iam_roles SET published_revision=2 WHERE company_id='*' AND id='custom_finance_review'")
        .execute(pool.raw())
        .await
        .unwrap();
    sqlx::raw_sql("INSERT INTO organization_nodes(id,kind,slug,display_name,parent_id,company_id,branch_id,status) VALUES('branch-1','branch','north','North','company','company','branch-1','active')")
        .execute(pool.raw())
        .await
        .unwrap();
    for company in ["company", "company-2"] {
        let mut tx = pool.raw().begin().await.unwrap();
        sqlx::query("INSERT INTO company_package_grants(company_id,package_id,package_version,state,starts_at,ends_at,version,reason,evidence,updated_at) VALUES($1,'recruit',1,'active',0,$2,1,'Synthetic recruit purchase','public synthetic evidence',$3)")
            .bind(company)
            .bind(NOW + 3_600_000)
            .bind(NOW - 1000)
            .execute(&mut *tx)
            .await
            .unwrap();
        sqlx::query("INSERT INTO company_package_grant_events(id,company_id,package_id,actor_id,request_hash,before_json,after_json,created_at) SELECT $1,company_id,package_id,'fixture-a','synthetic-request',NULL,jsonb_build_object('companyId',company_id,'packageId',package_id,'packageVersion',package_version,'state',state,'startsAt',starts_at,'endsAt',ends_at,'version',version,'reason',reason,'evidence',evidence),$2 FROM company_package_grants WHERE company_id=$3 AND package_id='recruit'")
            .bind(format!("recruit-origin-{company}"))
            .bind(NOW)
            .bind(company)
            .execute(&mut *tx)
            .await
            .unwrap();
        tx.commit().await.unwrap();
    }
    seed_talent(pool, "company", "1", "branch-1").await;
    seed_file(
        pool,
        "company",
        "cand-1",
        "talent_candidate",
        "cand-1",
        "cv",
        "origin/cand-1",
    )
    .await;
    seed_file(
        pool,
        "company",
        "offer-1",
        "talent_offer",
        "offer-1",
        "offer_document",
        "origin/offer-1",
    )
    .await;
    seed_file(
        pool,
        "company",
        "missing-1",
        "talent_candidate",
        "cand-1",
        "cv",
        "origin/missing-1",
    )
    .await;
}

async fn audits(pool: &DatabasePool, link: &str, outcome: &str) -> i64 {
    sqlx::query_scalar(
        "SELECT count(*) FROM attachment_access_events WHERE link_id=$1 AND outcome=$2",
    )
    .bind(link)
    .bind(outcome)
    .fetch_one(pool.raw())
    .await
    .unwrap()
}

async fn drift_trigger(pool: &DatabasePool, name: &str, outcome: &str, link: &str, effect: &str) {
    sqlx::raw_sql(sqlx::AssertSqlSafe(format!(
        "CREATE FUNCTION {name}() RETURNS trigger LANGUAGE plpgsql AS $$ BEGIN {effect};RETURN NEW;END $$;CREATE CONSTRAINT TRIGGER {name} AFTER INSERT ON attachment_access_events DEFERRABLE INITIALLY DEFERRED FOR EACH ROW WHEN(NEW.link_id='{link}' AND NEW.outcome='{outcome}') EXECUTE FUNCTION {name}()"
    )))
    .execute(pool.raw())
    .await
    .unwrap();
}

async fn drop_drift(pool: &DatabasePool, name: &str) {
    sqlx::raw_sql(sqlx::AssertSqlSafe(format!(
        "DROP TRIGGER {name} ON attachment_access_events;DROP FUNCTION {name}()"
    )))
    .execute(pool.raw())
    .await
    .unwrap();
}

fn run_read(
    p: &Prepared,
    cfg: TalentAttachmentContentConfiguration,
    company: CompanyId,
    selection: HoldingWorkspaceRequest,
    route: Route,
    link: String,
) -> impl std::future::Future<
    Output = Result<
        Result<
            Option<erpx_files_server::public::attachment_http::AttachmentContentHttpReply>,
            BusinessError,
        >,
        PgTransactionError<BusinessError>,
    >,
> + Send
+ '_ {
    let clock = p.system.scenario.clock.clone();
    p.authorizer.execute_with_sources(
        "acme.example.test",
        p.maker.clone(),
        selection,
        access(),
        TalentAttachmentSources {
            scheduled_release: false,
        },
        move |c, current| {
            let clock = clock.clone();
            let cfg = cfg.clone();
            let company = company.clone();
            let route = route.clone();
            let link = link.clone();
            Box::pin(async move {
                read_talent_link_content(TalentLinkRead {
                    connection: c,
                    current,
                    company: &company,
                    config: &cfg,
                    clock: &*clock,
                    link_id: &link,
                    variant: ContentVariant::Original,
                    selected: &route,
                })
                .await
            })
        },
    )
}

#[tokio::test]
async fn talent_attachment_lease_postgres_scenarios() {
    account::with_system(|system| async move {
        let p = setup(system).await;
        let pool = &p.system.holdings[0];
        seed_all(pool).await;
        let root = tempfile::tempdir().unwrap();
        write_object(root.path(), "origin/cand-1", BODY);
        write_object(root.path(), "origin/offer-1", BODY);
        let store = Arc::new(LocalOriginalStore::open(root.path(), 2).unwrap());
        let cfg = config(store);
        let company = CompanyId::new("company").unwrap();

        let candidate = run_read(&p, cfg.clone(), company.clone(), p.maker_selection.clone(), candidate_route("1"), "link-cand-1".into()).await.unwrap();
        let reply = candidate.expect("candidate bytes committed");
        assert_eq!(reply.expect("candidate reply").body, BODY);
        assert_eq!(audits(pool, "link-cand-1", "allowed").await, 1);
        assert_eq!(audits(pool, "link-cand-1", "denied").await, 0);

        let offer = run_read(&p, cfg.clone(), company.clone(), p.maker_selection.clone(), offer_route("1"), "link-offer-1".into()).await.unwrap();
        assert_eq!(offer.expect("offer bytes committed").expect("offer reply").body, BODY);
        assert_eq!(audits(pool, "link-offer-1", "allowed").await, 1);

        let drifted = Route::new("set-cand-1".into(), TalentTarget::Candidate, "cand-1".into(), "portfolio".into(), "record".into(), None).unwrap();
        let drift = run_read(&p, cfg.clone(), company.clone(), p.maker_selection.clone(), drifted, "link-cand-1".into()).await;
        assert!(matches!(drift, Err(PgTransactionError::Business(ref e)) if e.code == "TALENT_FILE_READ_CHANGED"), "{drift:?}");
        assert_eq!(audits(pool, "link-cand-1", "allowed").await, 1);
        assert_eq!(audits(pool, "link-cand-1", "denied").await, 0);

        for (name, effect) in [
            ("talent_drift_retention", "UPDATE talent_candidates SET retention_until='2020-01-01' WHERE id='cand-1'"),
            ("talent_drift_requisition", "UPDATE talent_requisitions SET description='Late original application source' WHERE id='req-1'"),
            ("talent_drift_legal_hold", "UPDATE attachments SET legal_hold=1 WHERE id='source-cand-1'"),
            ("talent_drift_assignment", "UPDATE assignments SET revoked_at=1800000000000,version=version+1 WHERE id='finance-fixture-a'"),
        ] {
            drift_trigger(pool, name, "allowed", "link-cand-1", effect).await;
            let outcome = run_read(&p, cfg.clone(), company.clone(), p.maker_selection.clone(), candidate_route("1"), "link-cand-1".into()).await;
            drop_drift(pool, name).await;
            assert!(matches!(outcome, Err(PgTransactionError::Business(ref e)) if e.code == "TALENT_FILE_READ_CHANGED"), "{name}: {outcome:?}");
            assert_eq!(audits(pool, "link-cand-1", "allowed").await, 1, "{name}");
        }

        let missing_route = Route::new("set-missing-1".into(), TalentTarget::Candidate, "cand-1".into(), "cv".into(), "record".into(), None).unwrap();
        let missing = run_read(&p, cfg.clone(), company.clone(), p.maker_selection.clone(), missing_route, "link-missing-1".into()).await.unwrap();
        match missing {
            Err(error) => assert_eq!(error.code, "FILE_UNAVAILABLE"),
            Ok(_) => panic!("missing object must deny"),
        }
        assert_eq!(audits(pool, "link-missing-1", "denied").await, 1);
        let reason: Option<String> = sqlx::query_scalar("SELECT reason FROM attachment_access_events WHERE link_id='link-missing-1' AND outcome='denied'")
            .fetch_one(pool.raw())
            .await
            .unwrap();
        assert_eq!(reason.as_deref(), Some("FILE_UNAVAILABLE"));

        let mut writer = pool.raw().begin().await.unwrap();
        sqlx::query("LOCK TABLE talent_candidates IN ROW EXCLUSIVE MODE").execute(&mut *writer).await.unwrap();
        let mut reader = pool.raw().begin().await.unwrap();
        sqlx::query("SET TRANSACTION ISOLATION LEVEL SERIALIZABLE").execute(&mut *reader).await.unwrap();
        let contended = lock_talent_attachment_sources(&mut reader, false).await;
        assert!(matches!(contended, Err(PgTransactionError::Persistence(ref e)) if e.code == "PRE_SNAPSHOT_LOCK_CONTENDED"), "{contended:?}");
        reader.rollback().await.unwrap();
        writer.rollback().await.unwrap();
    })
    .await;
}

#[tokio::test]
async fn talent_attachment_denial_witness_and_revoked_actor_postgres() {
    account::with_system(|system| async move {
        let p = setup(system).await;
        let pool = &p.system.holdings[0];
        seed_all(pool).await;
        let root = tempfile::tempdir().unwrap();
        write_object(root.path(), "origin/cand-1", BODY);
        let cfg = config(Arc::new(LocalOriginalStore::open(root.path(), 2).unwrap()));
        let clock = p.system.scenario.clock.clone();
        let company = CompanyId::new("company").unwrap();

        drift_trigger(pool, "talent_denied_drift", "denied", "link-cand-1", "UPDATE assignments SET version=version+1 WHERE id='finance-fixture-a'").await;
        let denied_before = audits(pool, "link-cand-1", "denied").await;
        let cfg2 = cfg.clone();
        let clock2 = clock.clone();
        let company2 = company.clone();
        let outcome = p
            .authorizer
            .execute_with_sources(
                "acme.example.test",
                p.maker.clone(),
                p.maker_selection.clone(),
                access(),
                TalentAttachmentSources { scheduled_release: false },
                move |c, current| {
                    let cfg = cfg2.clone();
                    let clock = clock2.clone();
                    let company = company2.clone();
                    Box::pin(async move {
                        sqlx::query("UPDATE assignments SET revoked_at=1800000000000 WHERE id='finance-fixture-a'")
                            .execute(&mut *c)
.await?;
                        read_talent_link_content(TalentLinkRead {
                            connection: c,
                            current,
                            company: &company,
                            config: &cfg,
                            clock: &*clock,
                            link_id: "link-cand-1",
                            variant: ContentVariant::Original,
                            selected: &candidate_route("1"),
                        })
.await
                    })
                },
            )
            .await;
        drop_drift(pool, "talent_denied_drift").await;
        assert!(matches!(outcome, Err(PgTransactionError::Business(ref e)) if e.code == "TALENT_FILE_READ_CHANGED"), "{outcome:?}");
        assert_eq!(audits(pool, "link-cand-1", "denied").await, denied_before);

        let cfg3 = cfg.clone();
        let clock3 = clock.clone();
        let company3 = company.clone();
        let revoked = p
            .authorizer
            .execute_with_sources(
                "acme.example.test",
                p.maker.clone(),
                p.maker_selection.clone(),
                access(),
                TalentAttachmentSources { scheduled_release: false },
                move |c, current| {
                    let cfg = cfg3.clone();
                    let clock = clock3.clone();
                    let company = company3.clone();
                    Box::pin(async move {
                        sqlx::query("UPDATE assignments SET revoked_at=1800000000000 WHERE id='finance-fixture-a'")
                            .execute(&mut *c)
.await?;
                        read_talent_link_content(TalentLinkRead {
                            connection: c,
                            current,
                            company: &company,
                            config: &cfg,
                            clock: &*clock,
                            link_id: "link-cand-1",
                            variant: ContentVariant::Original,
                            selected: &candidate_route("1"),
                        })
.await
                    })
                },
            )
            .await;
        assert!(matches!(revoked, Err(PgTransactionError::Business(ref e)) if e.code == "WORK_ROLE_UNAVAILABLE"), "{revoked:?}");
        assert_eq!(audits(pool, "link-cand-1", "denied").await, denied_before);
    })
    .await;
}

#[tokio::test]
async fn talent_attachment_non_transactional_and_two_company_postgres() {
    account::with_system(|system| async move {
        let p = setup(system).await;
        let pool = &p.system.holdings[0];
        seed_all(pool).await;
        let root = tempfile::tempdir().unwrap();
        write_object(root.path(), "origin/cand-1", BODY);
        write_object(root.path(), "origin/cand-2", BODY);
        let cfg = config(Arc::new(LocalOriginalStore::open(root.path(), 2).unwrap()));
        let clock = p.system.scenario.clock.clone();
        let company = CompanyId::new("company").unwrap();

        let cfg2 = cfg.clone();
        let clock2 = clock.clone();
        let company2 = company.clone();
        let pool2 = pool.clone();
        let outcome = p
            .authorizer
            .execute_with_sources(
                "acme.example.test",
                p.maker.clone(),
                p.maker_selection.clone(),
                access(),
                TalentAttachmentSources { scheduled_release: false },
                move |_c, current| {
                    let cfg = cfg2.clone();
                    let clock = clock2.clone();
                    let company = company2.clone();
                    let pool = pool2.clone();
                    Box::pin(async move {
                        let mut standalone = pool.raw().acquire().await?;
                        read_talent_link_content(TalentLinkRead {
                            connection: &mut standalone,
                            current,
                            company: &company,
                            config: &cfg,
                            clock: &*clock,
                            link_id: "link-cand-1",
                            variant: ContentVariant::Original,
                            selected: &candidate_route("1"),
                        })
                        .await
                    })
                },
            )
            .await;
        assert!(matches!(outcome, Err(PgTransactionError::Business(ref e)) if e.code == "TALENT_FILE_READ_TRANSACTION_REQUIRED"), "{outcome:?}");

        sqlx::raw_sql("INSERT INTO organization_nodes(id,kind,slug,display_name,parent_id,company_id,branch_id,status) VALUES('company-2','company','acme2','Acme Two',NULL,'company-2',NULL,'active'),('branch-2','branch','south','South','company-2','company-2','branch-2','active')")
            .execute(pool.raw())
            .await
            .unwrap();
        let session_id: String = sqlx::query_scalar("SELECT session_id FROM active_work_contexts WHERE user_id='fixture-a' AND company_id='company' LIMIT 1")
            .fetch_one(pool.raw())
            .await
            .unwrap();
        sqlx::query("INSERT INTO assignments(id,user_id,role,modules_json,company_id,valid_from,valid_until,version,scope_kind) VALUES('finance-fixture-a-2','fixture-a','custom_finance_review','[\"finance\"]','company-2',$1,$2,3,'holding')")
            .bind(NOW - 1000)
            .bind(NOW + 3_600_000)
            .execute(pool.raw())
            .await
            .unwrap();
        sqlx::query("INSERT INTO active_work_contexts(session_id,user_id,company_id,assignment_id,assignment_version,revision,expires_at,updated_at) VALUES($1,'fixture-a','company-2','finance-fixture-a-2',3,7,$2,$3)")
            .bind(&session_id)
            .bind(NOW + 3_600_000)
            .bind(NOW)
            .execute(pool.raw())
            .await
            .unwrap();
        seed_talent(pool, "company-2", "2", "branch-2").await;
        seed_file(pool, "company-2", "cand-2", "talent_candidate", "cand-2", "cv", "origin/cand-2").await;

        let selection2 = HoldingWorkspaceRequest {
            company_id: CompanyId::new("company-2").unwrap(),
            branch_slug: None,
            department_slug: None,
            expected: Some(ExpectedWorkSelection {
                revision: 7,
                assignment_id: AssignmentId::new("finance-fixture-a-2").unwrap(),
                assignment_version: 3,
            }),
            mutation: true,
        };
        let (first, second) = tokio::join!(
            run_read(&p, cfg.clone(), company.clone(), p.maker_selection.clone(), candidate_route("1"), "link-cand-1".into()),
            run_read(&p, cfg.clone(), CompanyId::new("company-2").unwrap(), selection2, candidate_route("2"), "link-cand-2".into()),
        );
        assert_eq!(first.unwrap().expect("first bytes committed").expect("first reply").body, BODY);
        assert_eq!(second.unwrap().expect("second bytes committed").expect("second reply").body, BODY);
    })
    .await;
}

#[tokio::test]
async fn talent_attachment_different_candidate_cannot_replay_scoped_approval_postgres() {
    account::with_system(|system| async move {
        let p = setup(system).await;
        let pool = &p.system.holdings[0];
        seed_all(pool).await;
        seed_talent(pool, "company", "3", "branch-1").await;
        seed_file(
            pool,
            "company",
            "cand-3",
            "talent_candidate",
            "cand-3",
            "cv",
            "origin/cand-3",
        )
        .await;
        let created_at = NOW - 10_000;
        sqlx::query("INSERT INTO upload_intents(id,owner_type,owner_id,purpose,original_name,media_type,declared_bytes,actual_bytes,checksum_sha256,staging_key,revision,status,created_by,expires_at,created_at,updated_at,company_id) VALUES('upload-foreign-1','asset','cand-3','cv','evidence.pdf','application/pdf',$1,$1,$2,'staging/foreign-1',1,'uploaded','fixture-a',$3,$4,$4,'company-2')")
            .bind(BODY.len() as i64)
            .bind(checksum(BODY))
            .bind(created_at + 10_000)
            .bind(created_at)
            .execute(pool.raw())
            .await
            .unwrap();
        sqlx::query("INSERT INTO attachments(id,upload_id,owner_type,owner_id,purpose,object_key,revision,original_name,media_type,bytes,checksum_sha256,created_by,created_at,company_id,detected_media_type,source_state,scanned_at,scanner_definition_at,preview_object_key,preview_media_type,preview_checksum_sha256,preview_bytes) VALUES('source-foreign-1','upload-foreign-1','asset','cand-3','cv','origin/foreign-1',1,'evidence.pdf','application/pdf',$1,$2,'fixture-a',$3,'company-2','application/pdf','available',$3,$3,'preview/foreign-1','image/webp',$2,$4)")
            .bind(BODY.len() as i64)
            .bind(checksum(BODY))
            .bind(created_at)
            .bind((BODY.len() * 2) as i64)
            .execute(pool.raw())
            .await
            .unwrap();
        sqlx::query("INSERT INTO attachment_links(id,set_id,attachment_id,state,binding_type,binding_id,bound_at,created_by,created_at,expires_at) VALUES('link-replay-1','set-cand-1','source-foreign-1','bound','record','record-replay-1',$1,'fixture-a',$2,$3)")
            .bind(created_at + 5)
            .bind(created_at)
            .bind(created_at + 3_600_000)
            .execute(pool.raw())
            .await
            .unwrap();
        let root = tempfile::tempdir().unwrap();
        write_object(root.path(), "origin/cand-3", BODY);
        write_object(root.path(), "origin/foreign-1", BODY);
        let cfg = config(Arc::new(LocalOriginalStore::open(root.path(), 2).unwrap()));
        let company = CompanyId::new("company").unwrap();

        let mut conn = pool.raw().acquire().await.unwrap();
        let owned_source = read_private_attachment_source(
            &mut conn,
            &company,
            &RecordId::new("link-cand-3").unwrap(),
        )
        .await
        .unwrap()
        .expect("same-company source isolated to its owner");
        assert_eq!(owned_source.set_id, "set-cand-3");
        assert_eq!(owned_source.target_id, "cand-3");
        assert!(
            read_private_attachment_source(
                &mut conn,
                &company,
                &RecordId::new("link-replay-1").unwrap(),
            )
            .await
            .unwrap()
            .is_none()
        );
        drop(conn);

        let legit = run_read(&p, cfg.clone(), company.clone(), p.maker_selection.clone(), candidate_route("3"), "link-cand-3".into()).await.unwrap();
        assert_eq!(legit.expect("cand-3 bytes committed").expect("cand-3 reply").body, BODY);
        assert_eq!(audits(pool, "link-cand-3", "allowed").await, 1);

        let replay = run_read(&p, cfg.clone(), company.clone(), p.maker_selection.clone(), candidate_route("1"), "link-cand-3".into()).await;
        assert!(matches!(replay, Err(PgTransactionError::Business(ref e)) if e.code == "TALENT_FILE_READ_CHANGED"), "{replay:?}");
        assert_eq!(audits(pool, "link-cand-3", "allowed").await, 1);
        assert_eq!(audits(pool, "link-cand-3", "denied").await, 0);

        let reciprocal = run_read(&p, cfg.clone(), company.clone(), p.maker_selection.clone(), candidate_route("3"), "link-cand-1".into()).await;
        assert!(matches!(reciprocal, Err(PgTransactionError::Business(ref e)) if e.code == "TALENT_FILE_READ_CHANGED"), "{reciprocal:?}");
        assert_eq!(audits(pool, "link-cand-1", "allowed").await, 0);
        assert_eq!(audits(pool, "link-cand-1", "denied").await, 0);

        let foreign = run_read(&p, cfg.clone(), company.clone(), p.maker_selection.clone(), candidate_route("1"), "link-replay-1".into()).await;
        assert!(matches!(foreign, Err(PgTransactionError::Business(ref e)) if e.code == "ATTACHMENT_LINK_NOT_FOUND"), "{foreign:?}");
        assert_eq!(audits(pool, "link-replay-1", "allowed").await, 0);
        assert_eq!(audits(pool, "link-replay-1", "denied").await, 0);
        assert_eq!(audits(pool, "link-cand-1", "allowed").await, 0);
    })
    .await;
}
