#![allow(dead_code)]
#[path = "../../support/rust-postgres.rs"]
mod fixture;
use erpx_files_server::public::attachment_content::{
    AttachmentContentAuthority, ContentFacts, ContentVariant, PgContentPorts, ReadContent,
    read_attachment_content,
};
use erpx_files_server::public::attachment_dispatcher::{
    AttachmentDispatchActor, DispatchedAttachmentScope,
};
use erpx_files_server::public::canonical_original::OriginalByteStore;
use erpx_files_server::public::field_visit_bind::FieldBindSet;
use erpx_files_server::public::finance_attachment_command::NoFinanceAttachmentVersionPort;
use erpx_files_server::public::generic_attachment_bind::{
    GenericBindAuthorizePort, GenericBindVersionPort, bind_generic_record_in_unit,
};
use erpx_files_server::public::quality_hold_policy::QualityHoldOperation;
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, MigrationTrack, PgTransactionError, PgUnitOfWork, PgWorkFuture,
    TransactionOptions, load_migrations, migrate_database,
};
use erpx_platform_shared_server::public::{
    AssignmentId, BusinessError, Clock, CompanyId, FailureKind, IdentifierSource, RecordId,
    TimestampMillis, UserId,
};
use erpx_workflow_server::public::commands::{
    CommandActor, CommandDisposition, CommandField, PgCommandAuthority, WorkflowRequest,
};
use erpx_workflow_server::public::workflow_wave3::ASSET_ATTACHMENT_VERSION_STEP_SQL;
use sha2::{Digest, Sha256};
use sqlx::PgConnection;
use std::sync::atomic::{AtomicU64, Ordering};

type Error = PgTransactionError<BusinessError>;
const NOW: i64 = 1_700_000_000_000;
const MAINT_STEP: &str =
    "UPDATE maintenance_work_orders SET version=version+1,updated_at=$1 WHERE id=$2 AND version=$3";

fn digest(body: &[u8]) -> String {
    hex::encode(Sha256::digest(body))
}

async fn migrate(pool: &DatabasePool) {
    let migrations = load_migrations(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../migrations/postgres"),
        MigrationTrack::HoldingWrite,
    )
    .await
    .unwrap();
    migrate_database(pool, MigrationTrack::HoldingWrite, &migrations)
        .await
        .unwrap();
}

struct FixedClock(i64);

impl Clock for FixedClock {
    fn now(&self) -> TimestampMillis {
        TimestampMillis::new(self.0)
    }
}

struct StubIds(AtomicU64);

impl IdentifierSource for StubIds {
    fn next(&mut self) -> RecordId {
        self.0.fetch_add(1, Ordering::SeqCst);
        RecordId::new(uuid::Uuid::new_v4().to_string()).unwrap()
    }
}

fn command_actor() -> CommandActor {
    CommandActor {
        user_id: UserId::new("actor").unwrap(),
        assignment_id: AssignmentId::new("assignment-1").unwrap(),
        role: "asset_attach_test".into(),
        company_id: CompanyId::new("company").unwrap(),
        branch_id: CommandField::Value("branch".into()),
        department_id: CommandField::Null,
        authority: CommandField::Omitted,
        iam: CommandField::Omitted,
        assignment_scope_kind: "holding".into(),
        assignment_scope_node_id: None,
    }
}

struct StubAuthority;

impl PgCommandAuthority for StubAuthority {
    async fn lock_sources(
        &mut self,
        _: &mut PgConnection,
        _: &WorkflowRequest,
    ) -> Result<(), Error> {
        Ok(())
    }

    async fn authorize(
        &mut self,
        _: &mut PgConnection,
        _: &WorkflowRequest,
    ) -> Result<CommandActor, Error> {
        Ok(command_actor())
    }

    async fn verify_command(
        &mut self,
        _: &mut PgConnection,
        _: &CommandActor,
        _: &WorkflowRequest,
        _: CommandDisposition,
    ) -> Result<(), Error> {
        Ok(())
    }
}

fn dispatch_actor() -> AttachmentDispatchActor {
    AttachmentDispatchActor {
        user_id: "actor".into(),
        company_id: "company".into(),
        assignment_id: "assignment-1".into(),
        role: "asset_attach_test".into(),
        email: "actor@example.com".into(),
        branch_id: Some("branch".into()),
        department_id: None,
        permissions: vec!["records.write".into(), "records.read".into()],
        modules: vec!["assets".into(), "maintenance".into(), "files".into()],
        holding_id: "h001".into(),
        assignment_scope: "holding".into(),
        scope_kind: "holding".into(),
        person_user_ids: vec!["actor".into()],
        session_id: "session-1".into(),
        branch_slug: None,
        department_slug: None,
        expires_at: 9_999_999_999_999,
    }
}

fn renumber(sql: &str) -> String {
    let mut out = sql.to_owned();
    for n in 1..=3 {
        out = out.replacen('?', &format!("${n}"), 1);
    }
    out
}

fn not_found() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "ATTACHMENT_TARGET_NOT_FOUND",
        "The actual Asset or Maintenance file source is unavailable.",
    )
}

fn target_changed() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "ATTACHMENT_TARGET_CHANGED",
        "The record changed before evidence was bound.",
    )
}

async fn actor_current(
    c: &mut PgConnection,
    user_id: &str,
    company_id: &str,
    permission: &str,
    now: i64,
) -> Result<bool, Error> {
    Ok(sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM assignments g WHERE g.id='assignment-1' AND g.user_id=$1 AND g.company_id=$2 AND iam_assignment_active(g.id,$3) AND iam_role_allows(g.role,g.company_id,$4))",
    )
    .bind(user_id)
    .bind(company_id)
    .bind(now)
    .bind(permission)
    .fetch_one(&mut *c)
    .await?)
}

async fn descriptor(
    c: &mut PgConnection,
    target_type: &str,
    target_id: &str,
    company_id: &str,
) -> Result<Option<(Option<String>, Option<String>, i64)>, Error> {
    let sql = match target_type {
        "asset" => {
            "SELECT branch_id,department_id,version FROM operational_assets WHERE id=$1 AND company_id=$2"
        }
        "maintenance_work" => {
            "SELECT branch_id,department_id,version FROM maintenance_work_orders WHERE id=$1 AND company_id=$2"
        }
        _ => return Ok(None),
    };
    Ok(
        sqlx::query_as(sqlx::AssertSqlSafe(sql))
            .bind(target_id)
            .bind(company_id)
            .fetch_optional(&mut *c)
            .await?,
    )
}

struct OwnerAuthorize;

impl GenericBindAuthorizePort for OwnerAuthorize {
    fn authorize<'a>(
        &'a self,
        c: &'a mut PgConnection,
        actor: &'a AttachmentDispatchActor,
        target_type: &'a str,
        purpose_key: &'a str,
        target_id: &'a str,
        operation: QualityHoldOperation,
        now: i64,
        _: &'a [&'a str],
        _: &'a [String],
    ) -> PgWorkFuture<'a, DispatchedAttachmentScope, BusinessError> {
        Box::pin(async move {
            if !matches!(
                (target_type, purpose_key),
                ("asset", "manual")
                    | ("asset", "nameplate_photo")
                    | ("maintenance_work", "service_report")
            ) {
                return Err(BusinessError::new(
                    FailureKind::InvalidInput,
                    "ATTACHMENT_TARGET_UNSUPPORTED",
                    "This file target has no atomic version guard.",
                )
                .into());
            }
            let permission = if operation.is_read() {
                "records.read"
            } else {
                "records.write"
            };
            if !actor_current(c, &actor.user_id, &actor.company_id, permission, now).await? {
                return Err(not_found().into());
            }
            let Some((branch_id, department_id, version)) =
                descriptor(c, target_type, target_id, &actor.company_id).await?
            else {
                return Err(not_found().into());
            };
            Ok(DispatchedAttachmentScope {
                company_id: actor.company_id.clone(),
                branch_id,
                department_id,
                version,
                editable: !operation.is_read(),
            })
        })
    }
}

struct OwnerVersions;

impl GenericBindVersionPort for OwnerVersions {
    fn assert_version<'a>(
        &'a self,
        c: &'a mut PgConnection,
        actor: &'a AttachmentDispatchActor,
        set: &'a FieldBindSet,
        expected_version: i64,
        _: &'a str,
    ) -> PgWorkFuture<'a, (), BusinessError> {
        Box::pin(async move {
            let sql = match set.target_type.as_str() {
                "asset" => {
                    "SELECT EXISTS(SELECT 1 FROM operational_assets WHERE id=$1 AND company_id=$2 AND version=$3)"
                }
                "maintenance_work" => {
                    "SELECT EXISTS(SELECT 1 FROM maintenance_work_orders WHERE id=$1 AND company_id=$2 AND version=$3)"
                }
                _ => return Err(not_found().into()),
            };
            let current: bool = sqlx::query_scalar(sqlx::AssertSqlSafe(sql))
                .bind(&set.target_id)
                .bind(&actor.company_id)
                .bind(expected_version)
                .fetch_one(&mut *c)
                .await?;
            if !current {
                return Err(BusinessError::new(
                    FailureKind::Conflict,
                    "ASSET_ATTACHMENT_CHANGED",
                    "The Asset file source or authority changed. Refresh before retrying.",
                )
                .into());
            }
            Ok(())
        })
    }

    fn bump_version<'a>(
        &'a self,
        c: &'a mut PgConnection,
        _: &'a AttachmentDispatchActor,
        set: &'a FieldBindSet,
        expected_version: i64,
        _: i64,
        now: i64,
        _: &'a str,
    ) -> PgWorkFuture<'a, (), BusinessError> {
        Box::pin(async move {
            let sql = match set.target_type.as_str() {
                "asset" => renumber(ASSET_ATTACHMENT_VERSION_STEP_SQL),
                "maintenance_work" => MAINT_STEP.to_owned(),
                _ => return Err(not_found().into()),
            };
            let done = sqlx::query(sqlx::AssertSqlSafe(sql.as_str()))
                .bind(now)
                .bind(&set.target_id)
                .bind(expected_version)
                .execute(&mut *c)
                .await?;
            if done.rows_affected() == 0 {
                return Err(target_changed().into());
            }
            Ok(())
        })
    }

    fn retain_version<'a>(
        &'a self,
        _: &'a mut PgConnection,
        _: &'a AttachmentDispatchActor,
        _: &'a FieldBindSet,
        _: i64,
    ) -> PgWorkFuture<'a, (), BusinessError> {
        Box::pin(async move { Ok(()) })
    }
}

struct OwnerReadAuthority;

impl AttachmentContentAuthority for OwnerReadAuthority {
    fn authorize<'a>(
        &'a self,
        c: &'a mut PgConnection,
        facts: &'a ContentFacts,
    ) -> PgWorkFuture<'a, (), BusinessError> {
        Box::pin(async move {
            if descriptor(c, &facts.target_type, &facts.target_id, &facts.company_id)
                .await?
                .is_none()
            {
                return Err(not_found().into());
            }
            if !actor_current(
                c,
                &facts.created_by,
                &facts.company_id,
                "records.read",
                NOW + 1000,
            )
            .await?
            {
                return Err(not_found().into());
            }
            Ok(())
        })
    }
}

struct Store(Vec<(String, Vec<u8>)>);

impl OriginalByteStore for Store {
    async fn read_verified(
        &self,
        key: &str,
        size: usize,
        checksum: &str,
        limit: usize,
    ) -> Result<Vec<u8>, BusinessError> {
        let body = self
            .0
            .iter()
            .find(|(name, _)| name == key)
            .map(|(_, bytes)| bytes.clone())
            .ok_or_else(|| {
                BusinessError::new(
                    FailureKind::Unavailable,
                    "FILE_UNAVAILABLE",
                    "The private file is temporarily unavailable.",
                )
            })?;
        assert_eq!(body.len(), size);
        assert_eq!(digest(&body), checksum);
        assert!(body.len() <= limit);
        Ok(body)
    }
}

async fn seed_actor(pool: &DatabasePool) {
    sqlx::raw_sql(
        "INSERT INTO iam_roles(company_id,id,name,built_in,published_revision,status) VALUES('*','asset_attach_test','Asset Attach',false,1,'active');\
         INSERT INTO iam_role_revisions(company_id,role_id,revision,permissions_json,grantable_json,scopes_json,created_by,created_at) VALUES('*','asset_attach_test',1,'[\"records.read\",\"records.write\"]','[]','[\"holding\",\"branch\",\"department\"]','fixture',0);\
         INSERT INTO assignments(id,user_id,role,modules_json,company_id,valid_from,valid_until,version,scope_kind) VALUES('assignment-1','actor','asset_attach_test','[\"assets\",\"maintenance\",\"files\"]','company',0,9007199254740991,1,'holding');\
         INSERT INTO hr_people(id,user_id,company_id,legal_name,country_code,created_by,created_at,updated_at) VALUES('person-actor','actor','company','Asset Actor','TH','fixture',0,0);\
         INSERT INTO hr_engagements(id,person_id,company_id,worker_type,employment_type,status,start_date,job_title,currency,created_by,created_at,updated_at) VALUES('engagement-actor','person-actor','company','employee','salaried','active','2000-01-01','Asset custodian','THB','fixture',0,0)",
    )
    .execute(pool.raw())
    .await
    .unwrap();
}

async fn seed_target(
    pool: &DatabasePool,
    prefix: &str,
    target_type: &str,
    target_id: &str,
    purpose: &str,
    filename: &str,
    media_type: &str,
    body: &[u8],
) {
    let raw = pool.raw();
    if target_type == "asset" {
        sqlx::query("INSERT INTO operational_assets(id,company_id,branch_id,department_id,code,name,category,currency,cost_minor,acquired_date,version,created_by,created_at,updated_at) VALUES($1,'company','branch',NULL,$2,'Attach Asset','equipment','THB',0,'2026-01-01',1,'actor',1000,1000)")
            .bind(target_id)
            .bind(format!("AA-{prefix}"))
            .execute(raw)
            .await
            .unwrap();
    } else {
        sqlx::query("INSERT INTO maintenance_work_orders(id,company_id,branch_id,department_id,asset_id,title,priority,status,owner_id,version,created_by,created_at,updated_at) VALUES($1,'company','branch',NULL,'asset-1','Attach Work','normal','in_progress','actor',1,'actor',1000,1000)")
            .bind(target_id)
            .execute(raw)
            .await
            .unwrap();
    }
    let object_key = format!("origin/{prefix}");
    sqlx::query("INSERT INTO upload_intents(id,owner_type,owner_id,purpose,original_name,media_type,declared_bytes,actual_bytes,checksum_sha256,staging_key,final_key,revision,status,created_by,expires_at,created_at,updated_at,owner_version,company_id,detected_media_type) VALUES($1,$2,$3,$4,$9,$10,$5,$5,$6,$7,$8,1,'ready','actor',20000,1000,1000,1,'company',$10)")
        .bind(format!("upload-{prefix}"))
        .bind(target_type)
        .bind(target_id)
        .bind(purpose)
        .bind(body.len() as i64)
        .bind(digest(body))
        .bind(format!("staging/{prefix}"))
        .bind(&object_key)
        .bind(filename)
        .bind(media_type)
        .execute(raw)
        .await
        .unwrap();
    sqlx::query("INSERT INTO attachments(id,upload_id,owner_type,owner_id,purpose,object_key,revision,original_name,media_type,bytes,checksum_sha256,created_by,created_at,company_id,detected_media_type,source_state,scanned_at,scanner_definition_at) VALUES($1,$2,$3,$4,$5,$6,1,$9,$10,$7,$8,'actor',1000,'company',$10,'available',1100,1100)")
        .bind(format!("source-{prefix}"))
        .bind(format!("upload-{prefix}"))
        .bind(target_type)
        .bind(target_id)
        .bind(purpose)
        .bind(&object_key)
        .bind(body.len() as i64)
        .bind(digest(body))
        .bind(filename)
        .bind(media_type)
        .execute(raw)
        .await
        .unwrap();
    sqlx::query("INSERT INTO attachment_sets(id,company_id,branch_id,department_id,target_type,target_id,component_kind,component_ref,purpose_key,expected_target_version,policy_version,classification,audience_json,required_count,max_files,state,bound_at,bound_command_id,created_by,created_at,updated_at) VALUES($1,'company','branch',NULL,$2,$3,'record',NULL,$4,1,1,'internal','{}',1,10,'draft',NULL,NULL,'actor',1000,1000)")
        .bind(format!("set-{prefix}"))
        .bind(target_type)
        .bind(target_id)
        .bind(purpose)
        .execute(raw)
        .await
        .unwrap();
    sqlx::query("INSERT INTO attachment_links(id,set_id,attachment_id,upload_intent_id,state,withdrawn_by,withdrawal_reason,withdrawn_at,bound_at,binding_type,binding_id,created_by,created_at,expires_at) VALUES($1,$2,$3,$4,'draft',NULL,NULL,NULL,NULL,NULL,NULL,'actor',1000,20000)")
        .bind(format!("link-{prefix}"))
        .bind(format!("set-{prefix}"))
        .bind(format!("source-{prefix}"))
        .bind(format!("upload-{prefix}"))
        .execute(raw)
        .await
        .unwrap();
}

async fn bind(pool: &DatabasePool, set_id: &str, key: &str) -> Result<i64, Error> {
    let set_id = set_id.to_owned();
    let key = key.to_owned();
    PgUnitOfWork::new(pool.clone())
        .run_once::<i64, BusinessError, _>(TransactionOptions::default(), move |c| {
            Box::pin(async move {
                let env = |name: &str| match name {
                    "ERPX_ATTACHMENTS_V2" => Some("true".to_owned()),
                    _ => None,
                };
                let actor = dispatch_actor();
                let clock = FixedClock(NOW);
                let mut ids = StubIds(AtomicU64::new(0));
                let mut authority = StubAuthority;
                let role_modules = vec!["files".to_owned()];
                let company = CompanyId::new("company").unwrap();
                let result = bind_generic_record_in_unit(
                    c,
                    &mut authority,
                    &clock,
                    &mut ids,
                    &OwnerAuthorize,
                    &OwnerVersions,
                    &NoFinanceAttachmentVersionPort,
                    &actor,
                    &company,
                    &set_id,
                    &key,
                    1,
                    &env,
                    &["records.write"],
                    &role_modules,
                    false,
                )
                .await?;
                Ok(result.version)
            })
        })
        .await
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

async fn read(pool: &DatabasePool, store: &Store, link: &str) -> Result<Vec<u8>, Error> {
    let ports = PgContentPorts::new(OwnerReadAuthority);
    let mut tx = pool.raw().begin().await.unwrap();
    let result = read_attachment_content(
        &mut *tx,
        &ports,
        store,
        ReadContent {
            company_id: "company",
            user_id: "actor",
            link_id: link,
            variant: ContentVariant::Original,
            now: NOW + 1000,
        },
    )
    .await
    .map(|reply| reply.body);
    tx.commit().await.unwrap();
    result
}

#[tokio::test]
async fn assets_attachment_bind_read_and_revoked_actor_postgres() {
    fixture::with_database(2, |pool| async move {
        migrate(&pool).await;
        seed_actor(&pool).await;
        let body_a: &[u8] = b"Original retired equipment evidence under Legal hold";
        let body_w: &[u8] = b"Retained legal-held maintenance_work evidence";
        seed_target(
            &pool,
            "asset",
            "asset",
            "asset-1",
            "manual",
            "evidence.pdf",
            "application/pdf",
            body_a,
        )
        .await;
        seed_target(
            &pool,
            "work",
            "maintenance_work",
            "work-1",
            "service_report",
            "evidence.pdf",
            "application/pdf",
            body_w,
        )
        .await;
        let store = Store(vec![
            ("origin/asset".into(), body_a.to_vec()),
            ("origin/work".into(), body_w.to_vec()),
        ]);
        for (set, link, key, table, target) in [
            ("set-asset", "link-asset", "asset-bind-key-0001", "operational_assets", "asset-1"),
            (
                "set-work",
                "link-work",
                "asset-bind-key-0002",
                "maintenance_work_orders",
                "work-1",
            ),
        ] {
            assert_eq!(bind(&pool, set, key).await.unwrap(), 2, "{set}");
            assert_eq!(bind(&pool, set, key).await.unwrap(), 2, "{set} replay");
            let state: (String, Option<String>, String) = sqlx::query_as(
                "SELECT s.state,s.bound_command_id,l.state FROM attachment_sets s JOIN attachment_links l ON l.set_id=s.id WHERE s.id=$1",
            )
            .bind(set)
            .fetch_one(pool.raw())
            .await
            .unwrap();
            assert_eq!(state, ("bound".into(), Some(key.into()), "bound".into()), "{set}");
            let version: i64 = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
                "SELECT version FROM {table} WHERE id='{target}'"
            )))
            .fetch_one(pool.raw())
            .await
            .unwrap();
            assert_eq!(version, 2, "{set}");
            let source = format!("source-{}", &set[4..]);
            sqlx::query("UPDATE attachments SET legal_hold=1 WHERE id=$1")
                .bind(&source)
                .execute(pool.raw())
                .await
                .unwrap();
            let bytes = read(&pool, &store, link).await.unwrap();
            let expected = if table == "operational_assets" { body_a } else { body_w };
            assert_eq!(bytes, expected, "{set}");
            assert_eq!(audits(&pool, link, "allowed").await, 1, "{set}");
            assert_eq!(audits(&pool, link, "denied").await, 0, "{set}");
        }
        sqlx::query("UPDATE assignments SET revoked_at=$1,version=version+1 WHERE id='assignment-1'")
            .bind(NOW)
            .execute(pool.raw())
            .await
            .unwrap();
        for link in ["link-asset", "link-work"] {
            let denied = read(&pool, &store, link).await;
            assert!(
                matches!(denied, Err(PgTransactionError::Business(ref e)) if e.code == "ATTACHMENT_TARGET_NOT_FOUND"),
                "{link}: {denied:?}"
            );
            assert_eq!(audits(&pool, link, "denied").await, 1, "{link}");
            assert_eq!(audits(&pool, link, "allowed").await, 1, "{link}");
        }
    })
    .await;
}

#[tokio::test]
async fn assets_nameplate_photo_bind_reread_and_outsider_bind_denied_postgres() {
    fixture::with_database(2, |pool| async move {
        migrate(&pool).await;
        seed_actor(&pool).await;
        let body_np: &[u8] = b"\xff\xd8\xff\xe0nameplate-photo-bytes";
        let body_np2: &[u8] = b"\xff\xd8\xff\xe0second-nameplate-bytes";
        seed_target(
            &pool,
            "np",
            "asset",
            "asset-np-1",
            "nameplate_photo",
            "nameplate.jpg",
            "image/jpeg",
            body_np,
        )
        .await;
        seed_target(
            &pool,
            "np2",
            "asset",
            "asset-np-2",
            "nameplate_photo",
            "nameplate-2.jpg",
            "image/jpeg",
            body_np2,
        )
        .await;
        let store = Store(vec![
            ("origin/np".into(), body_np.to_vec()),
            ("origin/np2".into(), body_np2.to_vec()),
        ]);
        assert_eq!(
            bind(&pool, "set-np", "asset-nameplate-bind-0001")
                .await
                .unwrap(),
            2
        );
        assert_eq!(
            bind(&pool, "set-np", "asset-nameplate-bind-0001")
                .await
                .unwrap(),
            2,
            "replay"
        );
        let state: (String, Option<String>, String) = sqlx::query_as(
            "SELECT s.state,s.bound_command_id,l.state FROM attachment_sets s JOIN attachment_links l ON l.set_id=s.id WHERE s.id='set-np'",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(
            state,
            ("bound".into(), Some("asset-nameplate-bind-0001".into()), "bound".into())
        );
        let version: i64 =
            sqlx::query_scalar("SELECT version FROM operational_assets WHERE id='asset-np-1'")
                .fetch_one(pool.raw())
                .await
                .unwrap();
        assert_eq!(version, 2);
        let reread = read(&pool, &store, "link-np").await.unwrap();
        assert_eq!(reread, body_np);
        assert_eq!(audits(&pool, "link-np", "allowed").await, 1);
        assert_eq!(audits(&pool, "link-np", "denied").await, 0);
        sqlx::query("UPDATE assignments SET revoked_at=$1,version=version+1 WHERE id='assignment-1'")
            .bind(NOW)
            .execute(pool.raw())
            .await
            .unwrap();
        let denied_bind = bind(&pool, "set-np2", "asset-nameplate-bind-denied-0002").await;
        assert!(
            matches!(denied_bind, Err(PgTransactionError::Business(ref e)) if e.code == "ATTACHMENT_TARGET_NOT_FOUND"),
            "{denied_bind:?}"
        );
        let denied_state: (String, Option<String>, String) = sqlx::query_as(
            "SELECT s.state,s.bound_command_id,l.state FROM attachment_sets s JOIN attachment_links l ON l.set_id=s.id WHERE s.id='set-np2'",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(denied_state, ("draft".into(), None, "draft".into()));
        let denied_version: i64 =
            sqlx::query_scalar("SELECT version FROM operational_assets WHERE id='asset-np-2'")
                .fetch_one(pool.raw())
                .await
                .unwrap();
        assert_eq!(denied_version, 1);
        let denied_read = read(&pool, &store, "link-np").await;
        assert!(
            matches!(denied_read, Err(PgTransactionError::Business(ref e)) if e.code == "ATTACHMENT_TARGET_NOT_FOUND"),
            "{denied_read:?}"
        );
        assert_eq!(audits(&pool, "link-np", "denied").await, 1);
        assert_eq!(audits(&pool, "link-np", "allowed").await, 1);
    })
    .await;
}
